# 发布、客户端更新与服务器部署

## v0.3.2

三条独立流程：PR / main 检查代码；版本标签构建并发布客户端；main 的服务端代码变更部署同步服务器。普通提交不会自动给用户安装软件。

### 客户端使用

首次从 0.3.1 或更旧版本升级，需要覆盖安装带更新功能的 0.3.2。之后启动约 8 秒后台检查，每 12 小时最多一次；也可在设置中关闭自动检查或手动检查。网络不可用时继续离线使用，不弹阻断对话框。

发现正式新版后侧栏显示提示，设置页可看更新说明。用户点击下载后验证更新签名，显示进度；下载成功再点击安装。确认前请保存编辑内容，安装前生成 `pre-update` 数据库快照并 checkpoint。任一步失败停止安装，保留当前程序与本地数据。Windows 使用 passive 安装模式，成功后重新打开。

应用更新签名用于校验发布者与文件完整性，不等于 Windows Authenticode 签名；当前 SmartScreen 仍可能提示。未同步的数据不因覆盖安装删除，更新不会强行要求联网同步。数据库迁移有独立备份，不能承诺把旧程序直接覆盖回去就能打开新结构。

### 自动检查

`.github/workflows/ci.yml` 在 PR 和 main 提交执行：前端类型 / Lint / 测试 / 构建 / 小程序逻辑检查、Windows Rust 测试与 Clippy、Linux 同步协议与服务器测试。Secrets 不参与 PR 检查，不使用 `pull_request_target` 执行贡献者代码。

### 正式发布

1. 在发布提交中同步更新 `package.json`、`src-tauri/Cargo.toml`、`tauri.conf.json` 版本与 CHANGELOG。
2. 合并已通过检查的代码到 main，再推送匹配的版本标签，例如 `v0.3.2`。
3. `release.yml` 重跑检查，Windows 构建 NSIS 与 `.sig`，Linux 构建 musl 静态服务器包。
4. `release-manifest.mjs` 校验签名文件存在，生成 `latest.json`、SHA256SUMS 与版本说明。
5. 所有构建成功后创建草稿 Release，附件全部上传成功才公开为 latest。失败不会将未完成附件的版本公开给客户端。

GitHub Actions Secrets：`TAURI_SIGNING_PRIVATE_KEY`、`TAURI_SIGNING_PRIVATE_KEY_PASSWORD`。验证公钥在 Tauri 配置中；私钥不提交。密钥丢失会影响旧客户端信任链，应保留离线安全备份。更新地址默认为当前 GitHub 仓库的正式 Release，可后续换成自托管 HTTPS 更新源；改变验证公钥需规划可信迁移。

首次启用时旧版本没有 updater，不能自动得到本功能，必须覆盖安装一次。暂不发布测试频道；当前只面向 Windows x86_64，后续平台可在清单增加独立条目。

### 同步服务自动部署

`deploy.yml` 只在 main 的 `sync/**` 或部署工作流变更时执行，避免每次改 UI 都重启服务器。先通过检查，再构建 Linux musl 静态二进制；生产作业需 `SYNC_DEPLOY_ENABLED=true`，并使用 `production` 环境。

GitHub Secrets：`SYNC_DEPLOY_KEY`、`SYNC_DEPLOY_HOST`、`SYNC_DEPLOY_KNOWN_HOSTS`、`SYNC_DEPLOY_HEALTH_URL`。主机密钥固定，禁止关闭 SSH 主机验证。环境可增加审批规则而无需更改工作流。

服务器 root-owned `/usr/local/sbin/grindlog-receive-release` 对应本仓库 `receive-release.sh`。专用 SSH key 通过 `restrict,command=...` 强制执行，仅接收提交 SHA、SHA256 和标准输入二进制；不能打开通用 Shell、转发端口或 SCP。签名发布凭据与部署凭据各自独立，可信 CI 仍有发布服务端代码的权限。

程序限制上传体积、校验哈希与 ELF、使用 flock 串行部署，先做数据库在线备份，再原子替换二进制。重启与健康检查失败自动恢复旧二进制，保留数据库备份及失败证据。部署版本和哈希在 `/opt/grindlog-releases/DEPLOYED_REVISION`、`DEPLOYED_SHA256`。外部 HTTPS 健康检查是额外验证。

**迁移边界**：当前同步服务仅向后兼容的存储结构可用二进制回滚。未来破坏性服务端 schema 迁移必须采用扩展 / 收缩发布，或在维护窗停止写入并明确恢复策略；禁止失败时自动把旧备份覆盖到正在写入的库，以免丢掉新数据。部署接收脚本本身由管理员审查安装，CI 不自行替换其安全边界。

禁用部署：把仓库变量 `SYNC_DEPLOY_ENABLED` 设为 `false`；无需影响客户端发布或 CI。紧急恢复旧程序由管理员选择已保留的二进制，先检查数据库兼容性。
