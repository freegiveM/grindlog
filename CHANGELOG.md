# Changelog

本项目的所有重要变更都记录在此文件中。

格式遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)，
版本号遵循 [语义化版本 2.0.0](https://semver.org/lang/zh-CN/)。

## [Unreleased]

### Added

- 项目文档：README、产品规格、架构设计、数据模型、路线图
- 仓库规范：贡献指南、`.gitignore`、`.gitattributes`、`.editorconfig`
- MIT 许可证
- 洞察设计文档：星图页、后台异步整理、八股主题规范化、力扣解法分类
- LLM 提示词模板：`bagu-normalize` v1、`lc-classify` v1
- `.env.example`：LLM 服务配置示例（默认 DeepSeek）
- M1 工程骨架：Tauri 2 + React 19 + TypeScript + Vite，ESLint / Prettier / vitest / rustfmt / clippy
- SQLite 存储（WAL、外键）、嵌入式迁移框架与 schema v1
- 逻辑日期与日切（默认 04:00）
- Repository 接口及 Tauri / Mock 两种实现
- 设计令牌与侧边导航布局
- 今日页：力扣 / 八股任务的添加、编辑、完成、删除，打卡状态与进度，补记标识，键盘快捷键

### Changed

- 产品规格、架构、数据模型、路线图补充星图与后台整理设计（新增 M5 里程碑）
