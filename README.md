# Grindlog

> 一款轻量、离线的桌面学习打卡工具，用于记录每日力扣刷题与八股文学习 / 复习进度。

![status](https://img.shields.io/badge/status-pre--alpha-orange)
![platform](https://img.shields.io/badge/platform-Windows-blue)
![stack](https://img.shields.io/badge/Tauri-2-24C8DB)

## 功能概览

首版（v0.1.0）计划提供：

- **今日**：规划当天任务，记录力扣题目与八股知识点，完成即自动打卡
- **历史**：月历查看每日记录，按题号 / 关键词 / 主题检索，查看同一题的历次练习
- **复习**：标记待复习并设置到期日，支持 +1 / +3 / +7 / +15 天快捷间隔
- **题单进度**：导入题单（如 Hot 100），显示完成进度
- **桌面集成**：系统托盘、全局快捷键快速打卡、窗口状态记忆
- **数据安全**：本地 SQLite 存储，启动自动备份，JSON 导入导出

后续版本（v0.3.0）计划提供：

- **星图**：星空背景下按学习频率显示主题星球，可拖动、点击有粒子特效
- **后台整理**：八股主题规范化、力扣解法分类，异步执行不影响保存（LLM 可选）

完整范围与里程碑见 [docs/roadmap.md](docs/roadmap.md)。

## 技术栈

| 层 | 选型 |
|---|---|
| 桌面框架 | Tauri 2 |
| 前端 | React 18 · TypeScript · Vite |
| 样式 | 原生 CSS（CSS 变量设计令牌） |
| 可视化 | d3-force · Canvas 2D |
| 后端 | Rust · rusqlite |
| 存储 | SQLite（WAL 模式） |
| 包管理 | pnpm |

架构说明见 [docs/architecture.md](docs/architecture.md)。

## 环境要求

- Node.js >= 20
- pnpm >= 9
- Rust stable（通过 rustup 安装）
- Windows 10/11，需 WebView2 Runtime（Windows 11 已内置）
- 可选：复制 `.env.example` 为 `.env` 并填写 LLM 配置，启用后台整理
- Tauri 系统依赖：参见 [Tauri 官方前置条件](https://v2.tauri.app/start/prerequisites/)

## 快速开始

> 工程骨架将在里程碑 M1 中创建，以下命令届时可用。

```bash
# 安装依赖
pnpm install

# 仅前端（浏览器预览，使用 mock 数据层）
pnpm dev

# 桌面端开发
pnpm tauri dev

# 构建安装包
pnpm tauri build
```

## 目录结构（规划）

```
.
├── src/                 # 前端（React + TS）
│   ├── app/             # 应用入口、路由、全局状态
│   ├── pages/           # 今日 / 历史 / 复习 / 星图 / 设置
│   ├── features/        # 按业务划分的组件与逻辑
│   ├── components/      # 通用 UI 组件
│   ├── repository/      # 数据访问接口及 tauri / mock 实现
│   ├── lib/             # 工具函数（日期、日切等）
│   └── styles/          # 设计令牌与全局样式
├── src-tauri/           # 桌面端（Rust）
│   ├── src/commands/    # Tauri 命令
│   ├── src/db/          # 连接、迁移、查询
│   ├── src/jobs/        # 后台任务队列与 handler
│   ├── src/llm/         # LLM 客户端
│   └── migrations/      # SQL 迁移脚本
├── resources/           # 内置离线题库等静态数据
└── docs/                # 项目文档
```

## 数据存储

- 数据库位于系统应用数据目录（Windows 为 `%APPDATA%` 下的应用目录），与安装目录分离，升级或重装不会丢失数据。
- 每次启动自动备份，保留最近 7 份。
- 所有数据仅保存在本机。启用 LLM 整理时，只发送主题名、题号和题名，心得与笔记不会发送。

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
