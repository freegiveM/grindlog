# 多端同步

> 状态：v0.3.0 实现。以 `src-tauri/migrations/0004_sync.sql`、`0005_study.sql` 与 `sync/` 代码为准。

## 目标与边界

- 两台及以上桌面端共享同一份学习记录，各自可离线使用，联网后自动合并
- **端到端加密**：服务器只保存密文，看不到题目、心得、笔记、日期等任何内容
- 同步默认关闭；不开启时应用与之前完全一样，是纯离线工具
- 服务端自托管，单个 Rust 二进制 + SQLite，部署在一台轻量服务器上即可
- 小程序通过同一协议同步知识包与学习进度，具体边界见 [卡片设计](cards.md)
- 未支持：多用户共享、通用网页端同步

## 总览

```
┌──────── 桌面端 A ────────┐                ┌──────── 桌面端 B ────────┐
│ 业务表 ─触发器─► outbox   │                │ outbox ◄─触发器─ 业务表   │
│ sync engine              │                │              sync engine │
│  序列化 → 补齐 → 加密     │                │     解密 → 合并 → 落库    │
└───────────┬──────────────┘                └──────────────┬───────────┘
            │ HTTPS  POST /v1/push · GET /v1/pull            │
            ▼                                               ▼
   Nginx (TLS, 限流) ──► grindlog-sync (127.0.0.1:8787) ──► sync.db (WAL)
                              只存 rid · seq · 密文
```

## 本地数据

### 记录标识

本地仍使用整数主键，现有查询不变。同步时每一行用与设备无关的**同步键**表示：

| 实体 | 表 | 同步键 |
|---|---|---|
| `problem` | problems | `frontend_id` |
| `topic` | topics | `category ␟ subject ␟ point` |
| `alias` | topic_aliases | `category ␟ alias_key` |
| `pattern` | problem_patterns | 题目的 `frontend_id` |
| `task` | tasks | `uid`（UUIDv7，新增列） |
| `attempt` | attempts | `uid` |
| `review` | reviews | `uid` |
| `list` | problem_lists | `uid` |
| `list_item` | problem_list_items | 题单 `uid` ␟ 题目 `frontend_id` |
| `setting` | meta | 设置项名，仅白名单：`day_cutoff`、`checkin_rule`、`half_life_days` |
| `study_pack` | study_packs | 知识包 id |
| `study_progress` | study_progress | 包 id / 卡片 id |

外键在同步正文里一律写成对方的同步键（如 `task.problem = "206"`），落库时再解析成本地整数 id。

不同步、各设备自行重建：`topic_stats`、`jobs`、`normalize_log`、`merge_suggestions`，以及 `meta` 中的本机状态（提醒记录、LLM 调用计数等）。

### 变更捕获

业务表上的 `AFTER INSERT / UPDATE / DELETE` 触发器把变更写入 `sync_outbox`，不需要改动现有 service 代码，以后新增的写入路径也不会漏记。

- 新行的 `uid` 由 `AFTER INSERT` 触发器补上（UUIDv7），现有 INSERT 语句不用改；已有行在迁移时一次性补齐
- 删除时触发器直接记录同步键，物理删除也能产生墓碑，`ON DELETE CASCADE` 级联删掉的行同样会被记录
- 同步键（题号、主题三元组、别名、`uid`）不可修改，`BEFORE UPDATE` 触发器会拒绝；主题改名通过合并实现
- 只有内容真的变了才记录：`ON CONFLICT DO UPDATE` 写回相同值不会产生同步
- 触发器只在 `sync_local.capture = '1'` 时记录：未开启同步时为 `0`；应用远端变更时在同一个事务里临时置 `0`，避免回声
- 写 outbox 用 DELETE + INSERT，不用 `INSERT OR REPLACE`：外层的 `INSERT OR IGNORE` 会覆盖触发器内的冲突策略
- 首次开启同步时，把现有全部行写入 outbox 作为初始上传

### 同步表（`0004_sync.sql`）

| 表 | 字段 | 说明 |
|---|---|---|
| sync_outbox | entity, key, op(`upsert`/`delete`), changed_at；PK(entity, key) | 待上传变更，同一行只保留最后一次 |
| sync_rows | entity, key, version, server_seq；PK(entity, key) | 每行已知的最新版本与服务器序号 |
| sync_pending | rid, seq, body, reason | 引用的父记录还没到，暂存后重试 |
| sync_local | key PK, value | `device_id`、`vault_id`、`cursor`、`server_url`、`enabled`、`last_sync_at`、`capture` |

`sync_*` 表都属于本机状态，不参与 JSON 导出导入。

### 版本号

每行的版本是一个混合逻辑时钟（HLC）字符串，定长，可直接按字典序比较：

```
<UTC 毫秒 13 位>.<计数 4 位>.<device_id 前 8 位十六进制>
```

生成新版本时取 `max(本机当前时间, 该行已知版本时间) + 1`，所以即使两台电脑时钟不一致，新改动也一定排在已知版本之后。冲突时版本大的胜出（最后写入者胜，LWW），时间相同按 device_id 定。

## 加密

### 密钥层级

```
同步口令 ──Argon2id(m=64 MiB, t=3, p=1, salt 16B)──► KEK
                                                   │ XChaCha20-Poly1305 包裹
随机 32 字节 Vault Key (VK) ◄────────────────────────┘  → key_envelope（存服务器）
   ├─ HKDF-SHA256("grindlog/v1/row-enc") ──► K_enc   行加密
   └─ HKDF-SHA256("grindlog/v1/row-id")  ──► K_id    行 id 混淆
```

- 修改口令只需要重新包裹 VK，不用重新加密数据
- 开启同步时显示一次**恢复码**（VK 加 2 字节校验的 Crockford Base32 编码，5 个字符一组；不分大小写，O/I/L 按 0/1/1 读，输错一位能被发现），口令忘了可以用它恢复。口令和恢复码都丢了，服务器上的数据就无法解密，但每台设备本地的数据不受影响
- 本机把 VK 和设备令牌存在 Windows 凭据管理器（`keyring` crate），不写进数据库和配置文件

### 行加密

- 行 id：`rid = HMAC-SHA256(K_id, entity ‖ 0x00 ‖ key)` 取前 16 字节。服务器无法从 rid 推出题号或 UUIDv7 里的时间
- 正文：`{ entity, key, version, deleted, data }` 的 JSON，压缩后补齐到 256 字节的整数倍，减少长度泄露
- 加密：XChaCha20-Poly1305，随机 24 字节 nonce，密文为 `0x01 ‖ nonce ‖ AEAD 输出`，`AAD = "grindlog-sync/v1/row\0" ‖ 0x01 ‖ rid ‖ vault_id`
  - 密文被挪到别的 rid 或别的 vault 下，解密会失败
  - 服务器回放旧密文时，客户端解出的 version 不比本地新，直接丢弃
- 服务器能看到的只有：rid、序号、密文长度（已补齐）、写入时间和来源设备

### 算法选择与抗量子

- 数据的机密性只依赖对称密码学：XChaCha20-Poly1305（256 位密钥）、Argon2id、HMAC-SHA256、HKDF。**不使用 RSA**，也不依赖任何非对称算法
- 量子计算对 256 位对称密钥的威胁（Grover 算法）只相当于安全强度减半，仍有约 128 位，足够使用
- 非对称算法只出现在两处：TLS 传输层（ECDHE / X25519）和发布签名（minisign / Ed25519）。即使 TLS 被攻破，攻击者也只能拿到密文和可吊销的设备令牌，看不到内容
- 唯一的薄弱点是同步口令：设置时做强度检查（zxcvbn 评分 ≥ 3，或至少 16 个字符），弱口令不能通过
- 以后 Nginx 和 OpenSSL 支持后，可以在 TLS 上启用 `X25519MLKEM768` 混合后量子密钥交换，协议本身不用改

### 已知限制

- 服务器可以扣留数据（不返回某些行），客户端无法察觉，只能保证不会被篡改或伪造
- 吊销设备只是阻止它继续访问服务器，它本地已有的 VK 仍然有效。需要彻底隔离时执行轮换 VK（后续实现：生成新 VK、全量重新加密上传）

## 认证与设备

设备令牌和同步口令相互独立：令牌决定能不能访问服务器，口令决定能不能解密。

- **第一台设备**：在服务器上执行 `grindlog-sync vault create`，得到一次性注册码（10 分钟有效）。桌面端填入服务器地址和注册码，设置同步口令，生成 VK 并上传 key_envelope
- **后续设备**：在已登录的设备上点「添加设备」，生成 8 位配对码（10 分钟、仅一次）。新设备用配对码换取自己的令牌和 key_envelope，再输入口令在本地解出 VK
- **令牌**：32 字节随机数，以 `Authorization: Bearer` 发送；服务器只存 SHA-256 哈希
- **设备 id**：服务器生成的随机 UUIDv4。HLC 用它的前 8 位十六进制作节点号，所以不能用 UUIDv7（前 8 位是时间戳，几乎同时注册的设备会撞号）
- **吊销**：`grindlog-sync devices revoke <id>`，立即生效
- 没有公开注册接口，注册码和配对码也只存哈希

## 协议

所有接口位于 `/v1`，请求和响应都是 JSON，二进制字段用 base64url。

| 接口 | 说明 |
|---|---|
| `POST /v1/enroll` | `{code, device_name}` → `{device_id, token, vault_id, key_envelope}` |
| `GET /v1/vault/key` | 读取 key_envelope |
| `PUT /v1/vault/key` | 修改口令后上传新 envelope，带 `base_version` 防止覆盖 |
| `POST /v1/pairing` | 生成配对码 |
| `POST /v1/push` | `{rows: [{rid, base_seq, ct}]}` → `{results: [...]}`，每行为 `{status: "stored", rid, seq}` 或 `{status: "conflict", rid, current_seq}` |
| `GET /v1/pull?since=&limit=` | 返回 `seq > since` 的行，按 seq 升序，带 `next` 与 `more` |
| `GET /healthz` | 存活与数据库检查，不需要认证 |

### 推送

- `base_seq` 是客户端最后一次看到的该行 seq，新行为 0。服务器发现当前 seq 与 base_seq 不同就返回冲突，不覆盖
- 每次推送最多 500 行、1 MiB，整批在一个事务里分配 seq
- 客户端遇到冲突：先拉取，按版本合并；本地仍然胜出就带新的 base_seq 重新推送

### 拉取与合并

1. 按 `cursor` 分页拉取，解密，丢弃版本不比本地新的行
2. 在一个事务内把 `capture` 置为 `0`，按同步键解析外键并落库；父记录缺失的行写入 `sync_pending`，本批结束后重试
3. **同一天重复的计划任务**：两台设备各自给同一天加了同一题（或同一知识点）的计划时，保留 uid 较小的一条，把另一条的练习记录挪过去，再把另一条标记删除。规则是确定的，两台设备会得到同样的结果
4. **同名题单**：`problem_lists.name` 唯一，而每台设备会各自建题单（包括内置题单）。名字冲突时 uid 较小的保留原名，另一条改名为「原名 · uid 末 4 位」；本机那条需要改名时会把改名写进 outbox。两台设备得到同样的结果
5. 远端删除的行如果在本地仍被引用（如题目还被复习引用），保留不删
6. 推进 `cursor`，恢复 `capture = 1`，入队 `refresh_stats`，发出 `sync://updated` 事件，前端静默刷新

### 触发时机

启动时、窗口隐藏时、窗口打开期间每 5 分钟、本地写入后防抖 10 秒，以及设置页的「立即同步」。离线或失败按 1 / 5 / 30 分钟退避，不打扰使用。

### 墓碑与压缩

服务器对每个 rid 只保留最新一条（删除也是一条密文墓碑）。墓碑保留 180 天，之后可以压缩。客户端的 cursor 早于压缩点时，服务器返回 `410`，客户端执行一次全量拉取。

## 服务端

部署模板与步骤见 [`sync/deploy/README.md`](../sync/deploy/README.md)，模板只含占位符，真实域名和凭据不进仓库。

### 存储（`sync.db`，WAL，`synchronous=NORMAL`）

| 表 | 字段 |
|---|---|
| vaults | id, key_envelope, envelope_version, next_seq, created_at |
| devices | id, vault_id, name, token_hash UNIQUE, created_at, last_seen_at, revoked_at |
| rows | vault_id, rid, seq, ct, size, device_id, updated_at；PK(vault_id, rid)，`WITHOUT ROWID` |
| enroll_codes | code_hash PK, vault_id, kind(`enroll`/`pairing`), expires_at, used_at |
| audit_log | id, ts, vault_id, device_id, action, rows, bytes, ip, status |

- 索引 `rows(vault_id, seq)`：拉取是一次索引范围扫描
- 每行只保留最新版本，存储量约等于本地数据量的密文大小
- 单个连接加互斥锁，SQLite 操作放在阻塞线程池里执行，`busy_timeout = 5s`。个人使用的并发量足够，以后需要再换成读连接池
- 注册码 16 位、配对码 8 位（Crockford Base32），10 分钟有效、只能用一次，只存 SHA-256

### 安全

- 服务只监听 `127.0.0.1:8787`，由 Nginx 终止 TLS（TLS 1.2 / 1.3，HSTS）
- Nginx：`client_max_body_size 2m`，对 `/v1/enroll` 和 `/v1/pairing` 单独 `limit_req`
- 应用内按设备令牌限流，认证失败按 IP 计数
- 日志不记录令牌、密文或请求体
- systemd 沙箱：专用用户、`ProtectSystem=strict`、`NoNewPrivileges`、`PrivateTmp`、`MemoryMax=256M`，只有 `/var/lib/grindlog-sync` 可写

### 运维与审计

| 命令 | 作用 |
|---|---|
| `grindlog-sync serve` | 启动服务（systemd 调用） |
| `grindlog-sync vault create` | 新建 vault 并生成注册码 |
| `grindlog-sync vault code <vault_id>` | 为已有 vault 重新生成注册码（所有设备都丢了时用） |
| `grindlog-sync devices list / revoke <id>` | 查看、吊销设备 |
| `grindlog-sync audit tail [-n 50]` | 查看最近的访问记录 |
| `grindlog-sync backup` | `VACUUM INTO` 生成在线备份 |
| `grindlog-sync stats` | 行数、库大小、各设备最后同步时间 |

- 审计记录每次推送、拉取、注册、配对、吊销：哪台设备、什么时候、多少行、多少字节、结果。保留 180 天
- 每晚由 systemd timer 备份，保留 14 份；再加上轻量服务器的快照。备份里也只有密文
- 结构化日志写入 journald：`journalctl -u grindlog-sync`

## 发布与更新

### 代码组织

```
sync/
├── proto/    协议类型、序列化、加解密（桌面端和服务端共用）
└── server/   axum 服务端与运维命令
```

`src-tauri` 通过路径依赖 `sync/proto`，加密逻辑只有一份实现，两端各自有测试。

### CI

- 推送 `sync-v*` 标签：运行测试，编译 `x86_64-unknown-linux-musl` 静态二进制，生成 `SHA256SUMS` 并用 minisign 签名，附加 GitHub 构建来源证明，发布到 GitHub Release
- minisign 私钥放在 GitHub Secrets，fork 的 PR 读不到；公钥提交在仓库里，并预置在服务器上
- 仓库里不保存任何服务器地址或登录凭据

### 服务器更新

`grindlog-sync-update [版本]`：

1. 从 GitHub Release 下载二进制、`SHA256SUMS` 和签名，用本机公钥验签后再校验哈希
2. 解压到 `/opt/grindlog-sync/releases/<版本>/`，先备份数据库
3. 切换 `current` 软链接并重启服务
4. 10 秒内 `/healthz` 不通过就切回上一个版本并重启
5. 保留最近 3 个版本

服务端数据库迁移只向前执行，每次迁移前自动备份。协议有不兼容的改动时使用新的 `/v2`，旧客户端在过渡期内继续可用。
