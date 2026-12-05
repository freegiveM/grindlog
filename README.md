# Grindlog

> 一款轻量、离线的桌面学习打卡工具，用于记录每日力扣刷题与八股文学习 / 复习进度。

![status](https://img.shields.io/badge/status-alpha-orange)
![platform](https://img.shields.io/badge/platform-Windows-blue)
![stack](https://img.shields.io/badge/Tauri-2-24C8DB)

## 功能概览

当前版本（v0.2.0）已提供：

- **今日**：分「力扣」「八股」两栏规划当天任务，勾选完成即自动打卡
- **快速打卡**：一行文字记一条，如 `206 二刷 15min 独立 头插法`，回车前预览解析结果
- **内置题库**：离线收录力扣热题 100，只填题号即可补全题名、难度与标签
- **记录**：心得 / 笔记、用时、是否独立完成、新学 / 复习；同一题自动累计「二刷、三刷」
- **补记与计划**：切换到过去日期即补记，切换到未来日期即提前规划
- **顺延**：之前没完成的计划可一键顺延到今天，并标注原日期
- **历史**：热力月历、本月统计，按题号 / 题名 / 知识点 / 心得搜索，查看同一题的历次练习
- **复习**：任务一键加入复习（+1 / +3 / +7 / +15 天），复习页按逾期 / 今天 / 接下来分组，完成后按次数建议下一轮间隔；到期后再做同一题自动销账
- **题单进度**：内置力扣热题 100 题单，可粘贴题号或 JSON 导入自定义题单，按难度统计进度，点题即加入今日计划
- **桌面集成**：系统托盘、关闭到托盘、全局快捷键快速打卡、窗口位置记忆、单实例运行
- **数据安全**：每天首次启动自动备份（保留最近 N 份），JSON 完整导出 / 导入（导入前自动备份）
- **统计**：年度热力图、连续打卡、难度 / 标签分布、周题量
- **Markdown 笔记**：心得与笔记支持 Markdown，代码块高亮
- **导出**：CSV（可用 Excel 分析）、Markdown（按日期整理），统计页一键导出本周回顾
- **每日提醒**：到点仍未打卡时弹出 Windows 系统通知
- **深色模式**
- **设置**：日切时间、关闭行为、快捷键、备份份数、每日提醒
- **本地存储**：SQLite（WAL），默认离线；可选同步只上传端到端加密后的数据

v0.3.0 开发构建新增：

- **星图**：星空背景下按学习频率显示主题星球，可拖动、点击有粒子特效
- **后台整理**：八股主题规范化、力扣解法分类，异步执行不影响保存（LLM 可选）
- **卡片学习**：47 张核心知识 / 场景 / 项目卡片、选择题、熟悉度评分和间隔复习，支持知识包导入导出
- **加密同步**：可选自托管服务，设备配对、密钥管理、后台同步，服务端只保存密文
- **小程序**：聚焦学习、到期复习与同步，支持离线；游客配置与运行方法见 [小程序说明](miniprogram/README.md)

卡片格式、算法与数据边界见 [知识卡片](docs/cards.md)。

各版本计划见 [docs/roadmap.md](docs/roadmap.md)。

## Quick Start

### 1. 准备环境

- Node.js >= 20、pnpm >= 9
- Rust stable（通过 [rustup](https://rustup.rs/) 安装，MSVC 工具链）
- Visual Studio 2022 Build Tools，勾选「使用 C++ 的桌面开发」
- Windows 10/11，需 WebView2 Runtime（Windows 11 已内置）
- 详见 [Tauri 官方前置条件](https://v2.tauri.app/start/prerequisites/)

> 国内网络下载 crates 较慢时，可在 `~/.cargo/config.toml` 中配置 [rsproxy](https://rsproxy.cn/) 镜像。

### 2. 运行

```bash
pnpm install          # 安装前端依赖
pnpm tauri dev        # 启动桌面端（首次需编译 Rust 依赖，约 1–2 分钟）
pnpm dev              # 浏览器预览；原有任务使用 mock，卡片保存在 localStorage
pnpm build:mini       # 构建微信小程序 SDK，再从开发者工具导入 miniprogram/
pnpm tauri build      # 构建 Windows 安装包（NSIS），产物在 src-tauri/target/release/bundle/
```

### 3. 使用说明

1. **快速打卡**：按 `Q` 聚焦顶部输入栏，输入一行后回车，默认记为已完成：
   - 力扣：`206 二刷 15min 独立 头插法注意 prev`，题名自动从题库补全，未识别的文字作为心得
   - 八股：`Redis 持久化 RDB 复习：fork 写时复制`，依次为分类、主题、知识点，冒号后为笔记
   - 可识别：`N刷`、`15min` / `15分钟`、`独立` / `题解`、`复习` / `新学`、`简单` / `中等` / `困难`；含 `计划` / `待做` 则加入计划而不打卡
2. **添加任务**：在「力扣」栏填写题号（题名留空会自动补全）；在「八股」栏填写分类、主题、知识点（可选）。
   选择「新学 / 复习」，勾选「已完成」可直接打卡，否则作为计划任务。
3. **完成打卡**：点击任务左侧圆圈即标记完成；当天完成至少 1 项，顶部显示「已打卡」并更新进度条。
4. **编辑记录**：悬停任务点击 ✎，可填写心得 / 笔记（支持 Markdown 和代码块）、用时、是否独立完成，`Ctrl+Enter` 保存、`Esc` 取消。
5. **删除**：点击 🗑 后再点一次「确认删除」（软删除，数据仍保留在库中）。
6. **切换日期**：用 `←` / `→` 或顶部箭头切换；过去日期添加的任务标记为「补记」，`T` 回到今天。
7. **顺延**：今天之前有未完成的计划时，今日页顶部会提示，点「顺延到今天」即可移过来。
8. **历史**：月历颜色越深表示完成越多，橙点表示含补记；点击日期查看当天记录，点击记录查看同一题 / 知识点的历次练习，「在今日页编辑」可跳转修改那一天。
9. **复习**：悬停任务点 ↻ 选择几天后复习，任务上会显示「待复习 MM/DD」。复习页可「加入今日」「推迟」「完成」（再选下一轮间隔或不再复习）；到期当天或之后完成同一题 / 知识点会自动结束这次复习。
10. **题单**：「题单」页查看各题单进度，实心为已完成、虚线为已在计划中；点击题目加入今日计划（做过的以复习方式加入）。「导入题单」支持每行一题（`206. 反转链表`、`1, 2, 3`）或 JSON，内置题库外的题需写题名。
11. **托盘与快捷键**：点 × 默认隐藏到托盘，托盘菜单可打开、快速打卡或退出；任意位置按 `Alt+Shift+G` 唤出窗口并聚焦快速打卡。再次启动程序会切回已运行的窗口。
12. **备份与迁移**：每天第一次启动自动备份到 `%APPDATA%\com.freegivem.grindlog\backups\`；设置页可立即备份、导出 / 导入 JSON（导入会替换全部数据，导入前自动备份）。
13. **日切**：默认凌晨 4 点前仍算前一天，熬夜刷题不会断签；可在设置页修改。
14. **统计**：「统计」页查看年度热力图、当前 / 最长连续打卡、难度与标签分布和每周题量；「导出本周回顾」会把本周记录与心得导出为 Markdown。
15. **导出阅读版**：设置页可导出 CSV（Excel 打开分析）或 Markdown（按日期整理全部记录与心得）。这两种格式只用于阅读，迁移和备份请用 JSON。
16. **每日提醒**：在设置页开启并选择时间（默认 21:30）。到点时如果当天还没有完成任何一项，会弹出系统通知，每天最多一次；点「测试」可立即发一条试试。

| 快捷键 | 功能 |
|---|---|
| `Alt+Shift+G` | 全局：唤出窗口并快速打卡（可在设置页修改） |
| `Q` | 聚焦快速打卡输入栏 |
| `N` | 聚焦力扣栏输入框，新建条目 |
| `←` / `→` | 前一天 / 后一天 |
| `T` | 回到今天 |
| `Ctrl+Enter` | 编辑时保存 |

### 4. 开发检查

```bash
pnpm typecheck && pnpm lint && pnpm test       # 前端类型检查、ESLint、vitest
cd src-tauri && cargo test && cargo clippy --all-targets -- -D warnings
```

## 技术栈

| 层 | 选型 |
|---|---|
| 桌面框架 | Tauri 2 |
| 前端 | React 19 · TypeScript · Vite |
| 样式 | 原生 CSS（CSS 变量设计令牌） |
| 可视化（规划） | d3-force · Canvas 2D |
| 后端 | Rust · rusqlite（bundled SQLite） |
| 存储 | SQLite（WAL 模式） |
| 工具 | pnpm · ESLint · Prettier · vitest · rustfmt · clippy |

架构说明见 [docs/architecture.md](docs/architecture.md)。

## 目录结构

```
.
├── src/                    # 前端（React + TS）
│   ├── app/                # 应用外壳与路由表
│   ├── pages/              # 页面：今日、历史、复习、题单、统计、设置
│   ├── features/           # tasks / quick / history / reviews / lists / stats 各功能组件与逻辑
│   ├── components/         # 通用 UI 组件（Icon、Segmented）
│   ├── repository/         # 数据访问接口及 tauri / mock 实现
│   ├── lib/                # 日期与日切、快捷键、桌面事件、主题、Markdown 渲染
│   └── styles/             # 设计令牌、全局与各页面样式
├── resources/catalog/      # 内置离线题库（Hot 100）
├── src-tauri/              # 桌面端（Rust）
│   ├── src/commands.rs     # Tauri 命令（薄转发层）
│   ├── src/desktop.rs      # 托盘、关闭到托盘、全局快捷键
│   ├── src/services/       # 业务逻辑：tasks / catalog / history / reviews / lists / stats / settings / backup / transfer / export / reminder
│   ├── src/db/             # 连接、迁移框架
│   ├── src/day.rs          # 逻辑日期与日切
│   └── migrations/         # SQL 迁移脚本（编译期嵌入）
└── docs/                   # 项目文档
```

## 数据存储

- 数据库位于 `%APPDATA%\com.freegivem.grindlog\data.db`，与安装目录分离，升级或重装不会丢失数据。
- 启动时自动执行未应用的迁移；若数据库版本比应用新，会拒绝打开以免损坏数据。
- 所有数据仅保存在本机。启用 LLM 整理（规划中）时，只发送主题名、题号和题名，心得与笔记不会发送。

## 文档

- [产品规格](docs/product-spec.md)：功能范围、打卡规则、非目标
- [架构设计](docs/architecture.md)
- [数据模型](docs/data-model.md)
- [洞察与后台整理](docs/insights.md)
- [路线图](docs/roadmap.md)
- [贡献指南](CONTRIBUTING.md)
- [变更日志](CHANGELOG.md)

## 许可证

[MIT](LICENSE)
