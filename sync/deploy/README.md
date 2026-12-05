# 部署同步服务

本目录是自建同步服务器的部署模板。模板只使用占位符：`sync.example.com`（域名）、`you@example.com`（证书邮箱）。真实的地址和凭据不要提交进仓库。

## 目录

| 文件 | 安装位置 |
|---|---|
| `nginx/grindlog-sync.conf` | Nginx 站点目录（如 `/etc/nginx/conf.d/`） |
| `nginx/grindlog-sync-proxy.conf` | `/etc/nginx/snippets/`（或修改 include 路径） |
| `systemd/grindlog-sync.service` | `/etc/systemd/system/` |
| `systemd/grindlog-sync-backup.service` / `.timer` | `/etc/systemd/system/` |
| `certbot/reload-nginx.sh` | `/etc/letsencrypt/renewal-hooks/deploy/` |

## 前提

- Linux x86_64，systemd，Nginx ≥ 1.25（使用 `http2 on;`）
- 域名 A 记录指向服务器，防火墙放行 80 / 443
- 8787 端口不要对公网开放，服务只监听回环地址

## 步骤

```sh
# 1. 编译（或从 Release 下载）
cd sync && cargo build --release -p grindlog-sync-server
install -m 755 target/release/grindlog-sync /usr/local/bin/grindlog-sync

# 2. 专用用户与数据目录
useradd --system --home-dir /var/lib/grindlog-sync --shell /sbin/nologin grindlog-sync
install -d -m 700 -o grindlog-sync -g grindlog-sync /var/lib/grindlog-sync

# 3. 证书（先只启用模板里的 80 端口 server 块）
mkdir -p /var/www/acme
certbot certonly --webroot -w /var/www/acme -d sync.example.com \
  --email you@example.com --agree-tos --no-eff-email
install -m 755 deploy/certbot/reload-nginx.sh /etc/letsencrypt/renewal-hooks/deploy/
certbot renew --dry-run

# 4. Nginx：替换域名后安装两个文件
nginx -t && nginx -s reload

# 5. systemd
cp deploy/systemd/* /etc/systemd/system/
systemctl daemon-reload
systemctl enable --now grindlog-sync.service grindlog-sync-backup.timer

# 6. 检查
curl https://sync.example.com/healthz   # ok
```

## 第一台设备

```sh
sudo -u grindlog-sync grindlog-sync vault create
```

输出 vault id 和一次性注册码（10 分钟有效）。在桌面端「设置 → 同步」填入服务器地址和注册码，再设置同步口令。之后的设备用已登录设备生成的配对码加入。

## 日常运维

```sh
sudo -u grindlog-sync grindlog-sync stats
sudo -u grindlog-sync grindlog-sync devices list
sudo -u grindlog-sync grindlog-sync devices revoke <id>
sudo -u grindlog-sync grindlog-sync audit tail -n 50
journalctl -u grindlog-sync -f
```

备份位于 `/var/lib/grindlog-sync/backups/`，每晚一份，保留 14 份，内容全是密文。恢复：停止服务，把备份复制为 `sync.db`（删除 `-wal` / `-shm`），属主改回 `grindlog-sync`，再启动服务。

## 面板管理的 Nginx（如宝塔）

- 站点文件放进面板的 vhost 目录，并用独立文件名，避免被面板重写
- 代理片段不要放进会被 `*.conf` 通配加载的目录，否则会在 http 层被错误引入；可以放到 Nginx 的 `conf/` 目录下，用相对路径 include
- 部署钩子里的 `nginx` 改成面板自带的二进制路径

## 更新已有部署

将受信任的 `sync/` 源码上传到服务器的专用构建目录，在服务器执行：

```sh
sh /absolute/path/to/sync/deploy/update-server.sh /absolute/path/to/sync
```

脚本先构建并备份数据库，再原子替换二进制、重启并检查健康状态；失败自动恢复上一二进制。旧二进制保存在带时间戳的 `.previous-*` 文件中。需要服务器已安装 Rust stable、curl、systemd；默认沿用模板的服务名与数据库位置。卡片实体对服务器仍是密文，无需新增明文业务表。
