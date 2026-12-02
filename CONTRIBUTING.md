# 贡献指南

## 分支策略

- `main`：始终保持可构建、可运行；只通过合并进入。
- 功能分支：`feat/<简述>`，如 `feat/today-page`
- 修复分支：`fix/<简述>`
- 其他：`docs/`、`refactor/`、`chore/` 前缀

完成后合并回 `main`，推荐使用 squash merge 保持历史清晰。

## 提交规范

遵循 [Conventional Commits](https://www.conventionalcommits.org/zh-hans/v1.0.0/)：

```
<type>(<scope>): <subject>
```

| type | 用途 |
|---|---|
| `feat` | 新功能 |
| `fix` | 缺陷修复 |
| `docs` | 文档 |
| `style` | 格式调整（不影响逻辑） |
| `refactor` | 重构 |
| `perf` | 性能优化 |
| `test` | 测试 |
| `build` | 构建系统、依赖 |
| `ci` | 持续集成 |
| `chore` | 其他杂项 |

常用 scope：`ui`、`today`、`history`、`review`、`repo`、`db`、`tauri`、`docs`。

破坏性变更在 footer 中写 `BREAKING CHANGE: ...`，或在 type 后加 `!`。

示例：

```
feat(today): support quick entry for leetcode problems
fix(db): keep WAL checkpoint on shutdown
docs(data-model): describe attempts table
```

## 版本与发布

- 遵循 [SemVer](https://semver.org/lang/zh-CN/)：`0.y.z` 阶段允许不兼容变更。
- 发布流程：
  1. 更新 `CHANGELOG.md`，将 `Unreleased` 内容移入新版本小节
  2. 同步 `package.json` 与 `src-tauri/tauri.conf.json`、`Cargo.toml` 中的版本号
  3. 提交 `chore(release): vX.Y.Z`
  4. 打附注标签：`git tag -a vX.Y.Z -m "vX.Y.Z"`

## 数据库变更

- 任何表结构变更必须新增迁移脚本，**不得修改已发布的迁移**。
- 迁移文件命名：`NNNN_<描述>.sql`，如 `0002_add_review_interval.sql`。
- 同步更新 [docs/data-model.md](docs/data-model.md)。

## 代码风格

- 前端：ESLint + Prettier（M1 引入）
- Rust：`cargo fmt`、`cargo clippy -- -D warnings`
- 提交前确保格式化与静态检查通过。

## 隐私约定

仓库中不得包含：个人信息、账号凭据、本机绝对路径、真实学习数据库文件。
示例数据请使用虚构内容。
