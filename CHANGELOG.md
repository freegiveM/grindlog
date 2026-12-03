# Changelog

本项目的所有重要变更都记录在此文件中。

格式遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)，
版本号遵循 [语义化版本 2.0.0](https://semver.org/lang/zh-CN/)。

## [Unreleased]

## [0.2.0] - 2026-12-03

### Added

- 统计页：年度热力图、连续打卡（当前 / 最长）、难度与标签分布、周题量
- 深色模式：复用 `theme-night` 设计令牌
- Markdown 笔记：心得 / 笔记支持 Markdown 渲染，代码块高亮按需加载
- 每日提醒：到设定时间（默认 21:30，默认关闭）当天仍未完成任何一项时，发送 Windows 系统通知，每个逻辑日最多一次；设置页可开关、选择时间、发送测试通知
- 导出 CSV：全部记录，UTF-8 BOM，单元格加引号，并防止公式注入，可直接用 Excel 打开
- 导出 Markdown：按日期分组，包含标签、心得与汇总；可导出全部历史或指定日期范围
- 周回顾：统计页一键导出本周（周一至周日）的 Markdown 回顾
- NSIS 安装包：`pnpm tauri build` 生成 `Grindlog_<version>_x64-setup.exe`（约 2.6 MiB）

## [0.1.0] - 2026-12-03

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
- 复习：任务一键加入复习（+1 / +3 / +7 / +15 天），同一题 / 知识点只保留一条待复习；复习页按逾期 / 今天 / 接下来分组，支持加入今日、推迟、完成并安排下一轮；到期后完成同一题自动销账
- 题单：首次启动内置「力扣热题 100」题单；粘贴题号列表或 JSON 导入自定义题单（整体成功或失败）；按难度统计进度，点题加入今日计划
- 桌面集成：系统托盘菜单、关闭到托盘、全局快捷键 `Alt+Shift+G` 唤出快速打卡、单实例运行、窗口位置与大小记忆
- 自动备份：每个逻辑日首次启动用 `VACUUM INTO` 备份数据库，保留最近 N 份（默认 7）；支持手动备份
- JSON 导出 / 导入：完整导出全部数据与设置；导入在单个事务中替换数据，校验格式、版本、列名与外键，导入前自动备份
- 设置页：日切时间、关闭到托盘、快捷键（被占用时回滚）、备份份数、打开数据文件夹

[Unreleased]: https://github.com/freegiveM/grindlog/compare/v0.2.0...HEAD
[0.2.0]: https://github.com/freegiveM/grindlog/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/freegiveM/grindlog/releases/tag/v0.1.0
