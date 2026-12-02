# 架构设计

## 总览

```
┌──────────────────────────── WebView ────────────────────────────┐
│  React UI  ──►  Repository 接口                                 │
│                    ├── TauriRepository  ──invoke──┐             │
│                    └── MockRepository (浏览器预览) │             │
└───────────────────────────────────────────────────┼─────────────┘
                                                    ▼
┌──────────────────────────── Rust ───────────────────────────────┐
│  commands/  ──►  services/  ──►  db/ (rusqlite, migrations)     │
│  tray · global-shortcut · autostart · notification · window-state│
└───────────────────────────────────┬─────────────────────────────┘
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

前端定义 `Repository` TypeScript 接口，两个实现：

- `TauriRepository`：通过 `@tauri-apps/api` 的 `invoke` 调用 Rust 命令
- `MockRepository`：内存 / IndexedDB 实现，用于 `pnpm dev` 浏览器预览与前端测试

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

## 插件

| 能力 | 方案 |
|---|---|
| 系统托盘 | Tauri 2 内置 tray API |
| 全局快捷键 | `tauri-plugin-global-shortcut` |
| 开机自启 | `tauri-plugin-autostart` |
| 系统通知 | `tauri-plugin-notification` |
| 窗口状态 | `tauri-plugin-window-state` |
| 单实例 | `tauri-plugin-single-instance` |

## 打包

- Windows NSIS 安装包
- WebView2 安装模式：`downloadBootstrapper`
- 暂无代码签名，SmartScreen 会提示风险，属预期行为
- 自动更新暂不实现，后续可接入 `tauri-plugin-updater`
