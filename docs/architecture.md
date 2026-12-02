# 架构设计

## 总览

```
┌──────────────────────────── WebView ─────────────────────────────┐
│  pages ─► features ─► Repository 接口                            │
│                          ├── TauriRepository ──invoke──┐         │
│                          └── MockRepository (浏览器预览)│         │
│  listen("insights://updated") ◄──────── event ─────────┼──┐      │
└────────────────────────────────────────────────────────┼──┼──────┘
                                                         ▼  │
┌──────────────────────────── Rust ────────────────────────┴───────┐
│  commands/ ─► services/ ─► db/ (rusqlite, migrations)            │
│                  │ enqueue                                       │
│                  ▼                                               │
│  jobs/ worker ─► handlers (normalize · classify · stats · sweep) │
│                  └─► llm/ (OpenAI 兼容客户端, prompts)            │
│  tray · global-shortcut · autostart · notification · window-state│
└──────────────────────────────┬───────────────────────────────────┘
                               ▼
                    app_data_dir/data.db (WAL)
```

## 关键决策

### 1. 业务 SQL 放在 Rust 端

前端只调用语义化命令（如 `add_task`、`complete_task`），不拼 SQL。

- 数据一致性与事务在一处保证
- 前端与存储解耦，便于测试与替换
- 相比 `tauri-plugin-sql`，避免业务逻辑散落在前端

### 2. Repository 抽象

前端定义 `Repository` TypeScript 接口，按领域拆分（`tasks`、`history`、`reviews`、`insights`、`settings`），两个实现：

- `TauriRepository`：通过 `@tauri-apps/api` 的 `invoke` 调用 Rust 命令
- `MockRepository`：内存实现，用于 `pnpm dev` 浏览器预览与前端测试

运行时根据是否处于 Tauri 环境自动选择。

### 3. 日期与日切

- 数据库统一存储 **本地逻辑日期**（`YYYY-MM-DD`）与 UTC 时间戳两种字段
- “逻辑日期”由日切时间计算：本地时间早于日切时间则归属前一天
- 日切计算在 Rust 端集中实现，前端只展示

### 4. 数据安全

- 数据库位于 Tauri `app_data_dir`，与安装目录分离
- 启用 `PRAGMA journal_mode=WAL`、`PRAGMA foreign_keys=ON`
- 启动时使用 SQLite backup API 生成快照，保留最近 7 份
- JSON 导出包含 `schema_version`，导入时校验并按需迁移

### 5. 迁移

- `src-tauri/migrations/NNNN_*.sql`，编译期嵌入二进制
- 启动时读取 `meta.schema_version`，依次执行未应用的迁移，单个迁移在事务中执行

### 6. 后台任务队列

- 写命令在事务内同时写入业务数据与 `jobs` 记录，提交后唤醒 worker；保存立即返回
- 单个 tokio worker 串行处理，使用独立数据库连接；WAL 下不阻塞前台
- 幂等键 `input_hash = hash(kind, payload, prompt_version)`；失败按 1 / 5 / 30 分钟退避，最多 3 次
- 完成后发出 `insights://updated` 事件，前端静默刷新
- 细节见 [洞察与后台整理](insights.md)

### 7. LLM 客户端

- 只依赖 OpenAI Chat Completions 协议，`base_url` / `model` / `api_key` 来自环境变量，默认 DeepSeek
- 提示词模板带版本号，`include_str!` 嵌入；输出必须是 JSON，经程序护栏校验后才落库
- 未配置或禁用时，`LlmClient` 返回 `Unavailable`，handler 退回本地规则

### 8. 可扩展性

新增功能时只增加模块，不修改核心流程：

| 扩展点 | 方式 |
|---|---|
| 新的后台整理 | 实现 `JobHandler` trait（`kind()` + `run()`），在注册表登记 |
| 新的记录类型 | `tasks.kind` 新增取值 + 对应实体表 + 迁移；前端在 `features/` 下新增目录 |
| 新的星图维度 | `topic_stats.dim` 新增取值，前端维度切换读取配置 |
| 新的 LLM 能力 | 新增提示词模板 + handler，共用 `LlmClient` |
| 新页面 | `pages/` 新增页面并在路由表登记，复用 `components/` 与设计令牌 |

## 依赖

| 能力 | 方案 |
|---|---|
| 系统托盘 | Tauri 2 内置 tray API |
| 全局快捷键 | `tauri-plugin-global-shortcut` |
| 开机自启 | `tauri-plugin-autostart` |
| 系统通知 | `tauri-plugin-notification` |
| 窗口状态 | `tauri-plugin-window-state` |
| 单实例 | `tauri-plugin-single-instance` |
| HTTP（LLM） | `reqwest`（rustls） |
| 环境变量 | `dotenvy` |
| 星图物理 | `d3-force` + Canvas 2D |

## 打包

- Windows NSIS 安装包
- WebView2 安装模式：`downloadBootstrapper`
- 暂无代码签名，SmartScreen 会提示风险，属预期行为
- 自动更新暂不实现，后续可接入 `tauri-plugin-updater`
