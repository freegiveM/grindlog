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
- 内置离线题库（力扣热题 100），只填题号即可补全题名、难度与标签；已录入过的题优先
- 快速录入：一行文字记录力扣或八股，识别「二刷」「15min」「独立 / 题解」「复习」「计划」等关键词，回车前预览解析结果（快捷键 `Q`）
- 未完成任务顺延：今日页提示之前未完成的计划，一键顺延并标注原日期
- 历史页：月度热力月历、补记标记、本月打卡天数 / 完成条目 / 计划完成率
- 历史搜索：按题号、题名、知识点或心得检索；查看同一题 / 知识点的历次记录
- 从历史页跳转到今日页编辑指定日期
