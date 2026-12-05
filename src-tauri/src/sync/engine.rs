//! Sync engine: enrollment, push, pull and merge. See docs/sync.md「认证与设备」「协议」.
//!
//! Device state lives in `sync_local`; the device token and the vault key live
//! in the OS credential store. Merging is last-writer-wins on HLC versions; a
//! local change carries the time it was made (`sync_outbox.changed_at`), so the
//! later edit wins regardless of which device pushes first.

use std::collections::HashMap;

use chrono::{DateTime, SecondsFormat, Utc};
use grindlog_sync_proto::ProtoError;
use grindlog_sync_proto::b64::{self, B64};
use grindlog_sync_proto::crypto::{KEY_LEN, KdfParams, KeyEnvelope, RowKeys, VaultKey};
use grindlog_sync_proto::hlc::{Clock, Version};
use grindlog_sync_proto::wire::{
    EnrollRequest, MAX_PULL_ROWS, MAX_PUSH_BYTES, MAX_PUSH_ROWS, PairingResponse, PushOutcome,
    PushRequest, PushRow, PutVaultKeyRequest, RowBody,
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde_json::Value;

use super::client::{NetError, Transport};
use super::codec::{self, Applied, Entity};
use super::secrets::Secrets;
use crate::error::{AppError, AppResult};

const TOKEN: &str = "device-token";
const VAULT_KEY: &str = "vault-key";
/// A joining device seeds its outbox with this time, so rows that already
/// exist on the server win over the local copy; rows only it has still upload.
const EPOCH: &str = "1970-01-01T00:00:00.000Z";
const PUSH_ROUNDS: usize = 3;
/// Headroom under the server's body limit for JSON framing.
const PUSH_BUDGET: usize = MAX_PUSH_BYTES - 64 * 1024;

pub const STAGE_CREATE: &str = "needs_create";
pub const STAGE_UNLOCK: &str = "needs_unlock";
pub const STAGE_ON: &str = "on";

fn sync_err(msg: impl Into<String>) -> AppError {
    AppError::Sync(msg.into())
}

fn proto(e: ProtoError) -> AppError {
    match e {
        ProtoError::Unwrap => sync_err("同步口令不正确"),
        other => sync_err(format!("同步数据无效：{other}")),
    }
}

// ------------------------------------------------------------ local state

fn local(c: &Connection, key: &str) -> AppResult<Option<String>> {
    Ok(
        c.query_row("SELECT value FROM sync_local WHERE key = ?1", [key], |r| {
            r.get(0)
        })
        .optional()?,
    )
}

fn set_local(c: &Connection, key: &str, value: &str) -> AppResult<()> {
    c.execute(
        "INSERT INTO sync_local (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

fn require(c: &Connection, key: &str) -> AppResult<String> {
    local(c, key)?.ok_or_else(|| sync_err(format!("同步状态缺少 {key}，请断开后重新连接")))
}

fn stage(c: &Connection) -> AppResult<Option<String>> {
    local(c, "stage")
}

fn expect_stage(c: &Connection, want: &str) -> AppResult<()> {
    if stage(c)?.as_deref() == Some(want) {
        return Ok(());
    }
    Err(sync_err(if want == STAGE_ON {
        "同步尚未开启"
    } else {
        "同步设置的步骤不对，请断开后重新连接"
    }))
}

fn token(secrets: &dyn Secrets) -> AppResult<String> {
    secrets
        .get(TOKEN)?
        .ok_or_else(|| sync_err("本机没有同步令牌，请断开后重新连接"))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// `off`, `needs_create`, `needs_unlock` or `on`.
    pub stage: String,
    pub server_url: Option<String>,
    pub device_id: Option<String>,
    pub device_name: Option<String>,
    pub last_sync_at: Option<String>,
    pub last_error: Option<String>,
    /// Local changes not yet uploaded.
    pub pending: i64,
}

pub fn status(c: &Connection) -> AppResult<Status> {
    Ok(Status {
        stage: stage(c)?.unwrap_or_else(|| "off".into()),
        server_url: local(c, "server_url")?,
        device_id: local(c, "device_id")?,
        device_name: local(c, "device_name")?,
        last_sync_at: local(c, "last_sync_at")?,
        last_error: local(c, "last_error")?,
        pending: c.query_row("SELECT count(*) FROM sync_outbox", [], |r| r.get(0))?,
    })
}

pub fn is_enabled(c: &Connection) -> AppResult<bool> {
    Ok(stage(c)?.as_deref() == Some(STAGE_ON))
}

pub fn server_url(c: &Connection) -> AppResult<String> {
    require(c, "server_url")
}

/// Time of the most recent local change still waiting for upload.
pub fn newest_change(c: &Connection) -> AppResult<Option<String>> {
    Ok(c.query_row("SELECT max(changed_at) FROM sync_outbox", [], |r| r.get(0))?)
}

// ----------------------------------------------------------- validation

/// `https://host[:port]`, trailing slash removed. Plain HTTP only for loopback.
pub fn normalize_url(url: &str) -> AppResult<String> {
    let url = url.trim().trim_end_matches('/');
    let host = url
        .strip_prefix("https://")
        .or_else(|| {
            url.strip_prefix("http://")
                .filter(|h| h.starts_with("127.0.0.1") || h.starts_with("localhost"))
        })
        .unwrap_or_default();
    if host.is_empty() || host.contains(char::is_whitespace) {
        return Err(sync_err(
            "服务器地址需以 https:// 开头，例如 https://sync.example.com",
        ));
    }
    Ok(url.to_owned())
}

/// At least 16 characters, or 12 with three of: lower, upper, digit, symbol.
pub fn check_passphrase(p: &str) -> AppResult<()> {
    let n = p.chars().count();
    let classes = [
        p.chars().any(char::is_lowercase),
        p.chars().any(char::is_uppercase),
        p.chars().any(|c| c.is_ascii_digit()),
        p.chars().any(|c| !c.is_alphanumeric()),
    ]
    .into_iter()
    .filter(|&b| b)
    .count();
    if n >= 16 || (n >= 12 && classes >= 3) {
        Ok(())
    } else {
        Err(sync_err(
            "同步口令至少 16 个字符，或 12 个字符以上且包含小写字母、大写字母、数字、符号中的三类",
        ))
    }
}

// ------------------------------------------------------------ enrollment

/// Exchange an enroll or pairing code for a device token. Returns the next
/// stage: `needs_create` (first device) or `needs_unlock`.
pub fn connect(
    c: &mut Connection,
    net: &dyn Transport,
    secrets: &dyn Secrets,
    server_url: &str,
    code: &str,
    device_name: &str,
) -> AppResult<String> {
    if stage(c)?.is_some() {
        return Err(sync_err("已经连接过同步服务器，请先断开"));
    }
    let code = code.trim();
    if code.is_empty() {
        return Err(sync_err("请填写注册码或配对码"));
    }
    let resp = net.enroll(&EnrollRequest {
        code: code.to_owned(),
        device_name: device_name.to_owned(),
    })?;
    secrets.set(TOKEN, &resp.token)?;
    let next = if resp.key_envelope.is_some() {
        STAGE_UNLOCK
    } else {
        STAGE_CREATE
    };
    let ev = resp.envelope_version.to_string();
    let tx = c.transaction()?;
    for (k, v) in [
        ("server_url", server_url),
        ("device_id", resp.device_id.as_str()),
        ("device_name", device_name),
        ("vault_id", resp.vault_id.as_str()),
        ("envelope_version", ev.as_str()),
        ("stage", next),
    ] {
        set_local(&tx, k, v)?;
    }
    tx.commit()?;
    Ok(next.to_owned())
}

/// First device: generate the vault key, wrap it with the passphrase and
/// upload the envelope. Returns the recovery code (shown once).
pub fn create_key(
    c: &mut Connection,
    net: &dyn Transport,
    secrets: &dyn Secrets,
    kdf: KdfParams,
    passphrase: &str,
) -> AppResult<String> {
    expect_stage(c, STAGE_CREATE)?;
    check_passphrase(passphrase)?;
    let token = token(secrets)?;
    let vault_id = require(c, "vault_id")?;
    let base = require(c, "envelope_version")?.parse().unwrap_or(0);
    let vk = VaultKey::generate().map_err(proto)?;
    let key_envelope = KeyEnvelope::seal(&vk, passphrase, &vault_id, kdf).map_err(proto)?;
    let req = PutVaultKeyRequest {
        key_envelope,
        base_version: base,
    };
    match net.put_key(&token, &req) {
        Ok(_) => {}
        Err(NetError::Conflict(_)) => {
            set_local(c, "stage", STAGE_UNLOCK)?;
            return Err(sync_err("另一台设备已经设置了同步口令，请输入那个口令"));
        }
        Err(e) => return Err(e.into()),
    }
    secrets.set(VAULT_KEY, &b64::encode(vk.as_bytes()))?;
    enable(c, false)?;
    Ok(vk.recovery_code())
}

/// Later devices: fetch the envelope and open it with the passphrase. A wrong
/// passphrase leaves the stage unchanged, so the user can simply retry.
pub fn unlock(
    c: &mut Connection,
    net: &dyn Transport,
    secrets: &dyn Secrets,
    passphrase: &str,
) -> AppResult<()> {
    expect_stage(c, STAGE_UNLOCK)?;
    let token = token(secrets)?;
    let vault_id = require(c, "vault_id")?;
    let env = net
        .get_key(&token)?
        .key_envelope
        .ok_or_else(|| sync_err("服务器上还没有密钥，请先在第一台设备上完成设置"))?;
    let vk = env.open(passphrase, &vault_id).map_err(proto)?;
    secrets.set(VAULT_KEY, &b64::encode(vk.as_bytes()))?;
    enable(c, true)
}

fn enable(c: &mut Connection, joined: bool) -> AppResult<()> {
    let tx = c.transaction()?;
    codec::seed_outbox(&tx)?;
    if joined {
        tx.execute("UPDATE sync_outbox SET changed_at = ?1", [EPOCH])?;
    }
    set_local(&tx, "cursor", "0")?;
    set_local(&tx, "capture", "1")?;
    set_local(&tx, "stage", STAGE_ON)?;
    tx.commit()?;
    Ok(())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pairing {
    pub code: String,
    pub expires_at: String,
}

/// One-time code for adding another device.
pub fn add_device(
    c: &Connection,
    net: &dyn Transport,
    secrets: &dyn Secrets,
) -> AppResult<Pairing> {
    expect_stage(c, STAGE_ON)?;
    let PairingResponse { code, expires_at } = net.pairing(&token(secrets)?)?;
    Ok(Pairing { code, expires_at })
}

/// Stop syncing on this device. Local data is kept; the server copy and the
/// device registration are untouched (revoke with the server admin CLI).
pub fn disable(c: &mut Connection, secrets: &dyn Secrets) -> AppResult<()> {
    let tx = c.transaction()?;
    tx.execute_batch(
        "DELETE FROM sync_outbox;
         DELETE FROM sync_rows;
         DELETE FROM sync_pending;
         DELETE FROM sync_local WHERE key <> 'capture';
         UPDATE sync_local SET value = '0' WHERE key = 'capture';",
    )?;
    tx.commit()?;
    secrets.delete(TOKEN)?;
    secrets.delete(VAULT_KEY)?;
    Ok(())
}

// ------------------------------------------------------------------ sync

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub pushed: usize,
    pub pulled: usize,
    pub applied: usize,
    pub conflicts: usize,
    pub skipped: usize,
}

struct Session {
    token: String,
    vault_id: String,
    keys: RowKeys,
    clock: Clock,
}

fn session(c: &Connection, secrets: &dyn Secrets) -> AppResult<Session> {
    expect_stage(c, STAGE_ON)?;
    let token = token(secrets)?;
    let raw = secrets
        .get(VAULT_KEY)?
        .ok_or_else(|| sync_err("本机没有同步密钥，请断开后重新连接"))?;
    let bytes: [u8; KEY_LEN] = b64::decode(&raw)
        .map_err(proto)?
        .try_into()
        .map_err(|_| sync_err("本机保存的同步密钥已损坏，请断开后重新连接"))?;
    let keys = VaultKey::from_bytes(bytes).row_keys();
    let node = Version::node_from_device_id(&require(c, "device_id")?).map_err(proto)?;
    let last = local(c, "clock")?.and_then(|v| v.parse().ok());
    Ok(Session {
        token,
        vault_id: require(c, "vault_id")?,
        keys,
        clock: Clock::new(node, last),
    })
}

/// Pull, then push; on conflicts pull again and retry a few times.
pub fn sync_once(
    c: &mut Connection,
    net: &dyn Transport,
    secrets: &dyn Secrets,
) -> AppResult<Report> {
    let mut s = session(c, secrets)?;
    let result = cycle(c, net, &mut s);
    set_local(c, "clock", &s.clock.last().to_string())?;
    match &result {
        Ok(_) => {
            let now = Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true);
            set_local(c, "last_sync_at", &now)?;
            c.execute("DELETE FROM sync_local WHERE key = 'last_error'", [])?;
        }
        Err(e) => set_local(c, "last_error", &e.to_string())?,
    }
    result
}

fn cycle(c: &mut Connection, net: &dyn Transport, s: &mut Session) -> AppResult<Report> {
    let mut r = Report::default();
    pull(c, net, s, &mut r)?;
    for _ in 0..PUSH_ROUNDS {
        if push(c, net, s, &mut r)? == 0 {
            break;
        }
        pull(c, net, s, &mut r)?;
    }
    Ok(r)
}

fn known(c: &Connection, entity: Entity, key: &str) -> AppResult<Option<(String, i64)>> {
    Ok(c.query_row(
        "SELECT version, server_seq FROM sync_rows WHERE entity = ?1 AND key = ?2",
        params![entity.as_str(), key],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()?)
}

fn record(c: &Connection, entity: Entity, key: &str, version: &str, seq: i64) -> AppResult<()> {
    c.execute(
        "INSERT INTO sync_rows (entity, key, version, server_seq) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(entity, key) DO UPDATE
         SET version = excluded.version, server_seq = excluded.server_seq",
        params![entity.as_str(), key, version, seq],
    )?;
    Ok(())
}

fn outbox_change(c: &Connection, entity: Entity, key: &str) -> AppResult<Option<String>> {
    Ok(c.query_row(
        "SELECT changed_at FROM sync_outbox WHERE entity = ?1 AND key = ?2",
        params![entity.as_str(), key],
        |r| r.get(0),
    )
    .optional()?)
}

fn ms(ts: &str) -> u64 {
    DateTime::parse_from_rfc3339(ts)
        .map(|d| d.timestamp_millis().max(0) as u64)
        .unwrap_or(0)
}

fn pull(c: &mut Connection, net: &dyn Transport, s: &mut Session, r: &mut Report) -> AppResult<()> {
    let mut cursor: i64 = local(c, "cursor")?
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    loop {
        let page = match net.pull(&s.token, cursor, MAX_PULL_ROWS) {
            Ok(page) => page,
            Err(NetError::Gone) if cursor != 0 => {
                cursor = 0;
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        r.pulled += page.rows.len();
        let tx = c.transaction()?;
        set_local(&tx, "capture", "0")?;
        for row in &page.rows {
            match s.keys.open(&s.vault_id, &row.rid.0, &row.ct.0) {
                Ok(body) => merge(&tx, s, &row.rid, row.seq, body, r)?,
                Err(e) => {
                    eprintln!("grindlog: sync: dropping undecryptable row: {e}");
                    r.skipped += 1;
                }
            }
        }
        retry_pending(&tx, r)?;
        set_local(&tx, "cursor", &page.next.to_string())?;
        set_local(&tx, "capture", "1")?;
        tx.commit()?;
        cursor = page.next;
        if !page.more {
            return Ok(());
        }
    }
}

fn merge(
    c: &Connection,
    s: &mut Session,
    rid: &B64,
    seq: i64,
    body: RowBody,
    r: &mut Report,
) -> AppResult<()> {
    let (Some(entity), Ok(version)) =
        (Entity::parse(&body.entity), body.version.parse::<Version>())
    else {
        r.skipped += 1;
        return Ok(());
    };
    s.clock.observe(version);
    if let Some((kv, _)) = known(c, entity, &body.key)?
        && kv.as_str() >= body.version.as_str()
    {
        // Our own push echoed back, or a replayed older row.
        return record(c, entity, &body.key, &kv, seq);
    }
    if let Some(changed) = outbox_change(c, entity, &body.key)? {
        if ms(&changed) > version.ms {
            // The local edit is newer: keep it and push it on top of `seq`.
            r.conflicts += 1;
            return record(c, entity, &body.key, &body.version, seq);
        }
        c.execute(
            "DELETE FROM sync_outbox WHERE entity = ?1 AND key = ?2",
            params![entity.as_str(), body.key],
        )?;
    }
    match codec::apply(c, entity, &body.key, body.deleted, &body.data) {
        Ok(Applied::Done) => {
            r.applied += 1;
            record(c, entity, &body.key, &body.version, seq)
        }
        Ok(Applied::MissingParent(why)) => {
            let raw = serde_json::to_vec(&body).map_err(|e| sync_err(e.to_string()))?;
            c.execute(
                "INSERT INTO sync_pending (rid, seq, body, reason, created_at)
                 VALUES (?1, ?2, ?3, ?4, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
                 ON CONFLICT(rid) DO UPDATE
                 SET seq = excluded.seq, body = excluded.body, reason = excluded.reason",
                params![b64::encode(&rid.0), seq, raw, why],
            )?;
            Ok(())
        }
        Err(e) => {
            eprintln!(
                "grindlog: sync: skipping {} {:?}: {e}",
                body.entity, body.key
            );
            r.skipped += 1;
            record(c, entity, &body.key, &body.version, seq)
        }
    }
}

/// Rows whose parent arrived later; repeat while progress is made.
fn retry_pending(c: &Connection, r: &mut Report) -> AppResult<()> {
    loop {
        let rows: Vec<(String, i64, Vec<u8>)> = {
            let mut st = c.prepare("SELECT rid, seq, body FROM sync_pending ORDER BY seq")?;
            st.query_map([], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)))?
                .collect::<Result<_, _>>()?
        };
        let mut progressed = false;
        for (rid, seq, raw) in rows {
            let parsed = serde_json::from_slice::<RowBody>(&raw)
                .ok()
                .and_then(|b| Entity::parse(&b.entity).map(|e| (e, b)));
            let outcome = match &parsed {
                Some((e, b)) => codec::apply(c, *e, &b.key, b.deleted, &b.data),
                None => Err(sync_err("bad pending row")),
            };
            match outcome {
                Ok(Applied::MissingParent(_)) => continue,
                Ok(Applied::Done) => {
                    if let Some((e, b)) = &parsed {
                        record(c, *e, &b.key, &b.version, seq)?;
                    }
                    r.applied += 1;
                    progressed = true;
                }
                Err(e) => {
                    eprintln!("grindlog: sync: dropping pending row: {e}");
                    r.skipped += 1;
                }
            }
            c.execute("DELETE FROM sync_pending WHERE rid = ?1", [rid])?;
        }
        if !progressed {
            return Ok(());
        }
    }
}

struct Outgoing {
    entity: Entity,
    key: String,
    changed_at: String,
    version: String,
}

/// Upload the outbox in batches; returns how many rows hit a conflict.
fn push(
    c: &mut Connection,
    net: &dyn Transport,
    s: &mut Session,
    r: &mut Report,
) -> AppResult<usize> {
    let outbox: Vec<(String, String, String)> = {
        let mut st = c.prepare(
            "SELECT entity, key, changed_at FROM sync_outbox ORDER BY changed_at, entity, key",
        )?;
        st.query_map([], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)))?
            .collect::<Result<_, _>>()?
    };
    let mut conflicts = 0;
    let mut it = outbox.into_iter().peekable();
    while it.peek().is_some() {
        let mut rows = Vec::new();
        let mut sent: HashMap<Vec<u8>, Outgoing> = HashMap::new();
        let mut bytes = 0;
        while let Some((e, key, changed_at)) = it.peek().cloned() {
            if rows.len() >= MAX_PUSH_ROWS {
                break;
            }
            let Some(entity) = Entity::parse(&e) else {
                it.next();
                c.execute("DELETE FROM sync_outbox WHERE entity = ?1", [&e])?;
                continue;
            };
            let data = codec::read(c, entity, &key)?;
            let prior = known(c, entity, &key)?;
            // The version carries the time of the edit, not of the upload.
            let version = s
                .clock
                .tick(
                    ms(&changed_at),
                    prior.as_ref().and_then(|(v, _)| v.parse().ok()),
                )
                .to_string();
            let body = RowBody {
                entity: e.clone(),
                key: key.clone(),
                version: version.clone(),
                deleted: data.is_none(),
                data: data.unwrap_or(Value::Null),
            };
            let (rid, ct) = match s.keys.seal(&s.vault_id, &body) {
                Ok(sealed) => sealed,
                Err(err) => {
                    eprintln!("grindlog: sync: cannot upload {e} {key:?}: {err}");
                    it.next();
                    r.skipped += 1;
                    c.execute(
                        "DELETE FROM sync_outbox WHERE entity = ?1 AND key = ?2",
                        params![e, key],
                    )?;
                    continue;
                }
            };
            let size = (rid.len() + ct.len()) * 4 / 3 + 64;
            if !rows.is_empty() && bytes + size > PUSH_BUDGET {
                break;
            }
            it.next();
            bytes += size;
            rows.push(PushRow {
                rid: B64(rid.to_vec()),
                base_seq: prior.map_or(0, |(_, seq)| seq),
                ct: B64(ct),
            });
            sent.insert(
                rid.to_vec(),
                Outgoing {
                    entity,
                    key,
                    changed_at,
                    version,
                },
            );
        }
        if rows.is_empty() {
            continue;
        }
        let resp = net.push(&s.token, &PushRequest { rows })?;
        let tx = c.transaction()?;
        for outcome in resp.results {
            match outcome {
                PushOutcome::Stored { rid, seq } => {
                    let Some(o) = sent.get(&rid.0) else { continue };
                    record(&tx, o.entity, &o.key, &o.version, seq)?;
                    // A newer local edit made during the upload stays queued.
                    tx.execute(
                        "DELETE FROM sync_outbox WHERE entity = ?1 AND key = ?2 AND changed_at = ?3",
                        params![o.entity.as_str(), o.key, o.changed_at],
                    )?;
                    r.pushed += 1;
                }
                PushOutcome::Conflict { .. } => conflicts += 1,
            }
        }
        tx.commit()?;
    }
    r.conflicts += conflicts;
    Ok(conflicts)
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use grindlog_sync_proto::wire::{EnrollResponse, PullResponse, PushResponse, VaultKeyResponse};
    use grindlog_sync_server::store::{Store, StoreError};
    use rusqlite::types::Value as SqlValue;

    use super::*;
    use crate::db;
    use crate::services::lists;
    use crate::services::tasks::{self, NewTask, Status as TaskStatus};
    use crate::sync::secrets::Memory;

    const URL: &str = "https://sync.example.com";
    const PASS: &str = "correct horse battery staple";
    const FAST: KdfParams = KdfParams {
        m_kib: 64,
        t: 1,
        p: 1,
    };

    /// The real server store, called in-process instead of over HTTP.
    struct Local(Arc<Mutex<Store>>);

    fn net_err(e: StoreError) -> NetError {
        match e {
            StoreError::Unauthorized => NetError::Unauthorized,
            StoreError::Conflict(m) => NetError::Conflict(m),
            other => NetError::Status(500, other.to_string()),
        }
    }

    impl Transport for Local {
        fn enroll(&self, req: &EnrollRequest) -> Result<EnrollResponse, NetError> {
            let mut g = self.0.lock().unwrap();
            let s = &mut *g;
            s.enroll(&req.code, &req.device_name, None).map_err(net_err)
        }

        fn get_key(&self, token: &str) -> Result<VaultKeyResponse, NetError> {
            let mut g = self.0.lock().unwrap();
            let s = &mut *g;
            let sess = s.auth(Some(token), None).map_err(net_err)?;
            s.envelope(&sess).map_err(net_err)
        }

        fn put_key(
            &self,
            token: &str,
            req: &PutVaultKeyRequest,
        ) -> Result<VaultKeyResponse, NetError> {
            let mut g = self.0.lock().unwrap();
            let s = &mut *g;
            let sess = s.auth(Some(token), None).map_err(net_err)?;
            let envelope_version = s
                .put_envelope(&sess, &req.key_envelope, req.base_version, None)
                .map_err(net_err)?;
            Ok(VaultKeyResponse {
                key_envelope: Some(req.key_envelope.clone()),
                envelope_version,
            })
        }

        fn pairing(&self, token: &str) -> Result<PairingResponse, NetError> {
            let mut g = self.0.lock().unwrap();
            let s = &mut *g;
            let sess = s.auth(Some(token), None).map_err(net_err)?;
            let (code, expires) = s.pairing(&sess, None).map_err(net_err)?;
            Ok(PairingResponse {
                code,
                expires_at: expires.to_string(),
            })
        }

        fn push(&self, token: &str, req: &PushRequest) -> Result<PushResponse, NetError> {
            let mut g = self.0.lock().unwrap();
            let s = &mut *g;
            let sess = s.auth(Some(token), None).map_err(net_err)?;
            let results = s.push(&sess, &req.rows, None).map_err(net_err)?;
            Ok(PushResponse { results })
        }

        fn pull(&self, token: &str, since: i64, limit: usize) -> Result<PullResponse, NetError> {
            let mut g = self.0.lock().unwrap();
            let s = &mut *g;
            let sess = s.auth(Some(token), None).map_err(net_err)?;
            s.pull(&sess, since, Some(limit), None).map_err(net_err)
        }
    }

    struct Device {
        c: Connection,
        s: Memory,
    }

    fn device() -> Device {
        let mut c = db::open_in_memory().unwrap();
        lists::ensure_builtin(&mut c).unwrap();
        Device {
            c,
            s: Memory::default(),
        }
    }

    fn server() -> (Local, String) {
        let net = Local(Arc::new(Mutex::new(Store::open_in_memory().unwrap())));
        let (_, code) = net.0.lock().unwrap().create_vault().unwrap();
        (net, code)
    }

    fn task_status(c: &Connection, uid: &str) -> SqlValue {
        c.query_row("SELECT status FROM tasks WHERE uid = ?1", [uid], |r| {
            r.get(0)
        })
        .unwrap()
    }

    fn list_names(c: &Connection) -> Vec<String> {
        let mut st = c
            .prepare("SELECT name FROM problem_lists ORDER BY name")
            .unwrap();
        st.query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    #[test]
    fn validates_urls_and_passphrases() {
        assert_eq!(normalize_url(" https://a.b/ ").unwrap(), "https://a.b");
        assert!(normalize_url("http://127.0.0.1:8787").is_ok());
        assert!(normalize_url("http://sync.example.com").is_err());
        assert!(normalize_url("https://").is_err());
        assert!(check_passphrase("short").is_err());
        assert!(check_passphrase("onlylowercaseletters").is_ok());
        assert!(check_passphrase("Abcdef12345!").is_ok());
        assert!(check_passphrase("abcdefgh1234").is_err());
    }

    #[test]
    fn two_devices_converge_through_the_server() {
        let (net, code) = server();
        let mut a = device();
        let t = tasks::add(&mut a.c, NewTask::lc("2026-11-01", "206")).unwrap();
        let uid: String =
            a.c.query_row("SELECT uid FROM tasks WHERE id = ?1", [t.id], |r| r.get(0))
                .unwrap();

        crate::services::study::ensure_builtin(&a.c).unwrap();
        let card_id = "backend-core-v1/java-equals";
        crate::services::study::grade(
            &mut a.c,
            card_id,
            crate::services::study::Rating::Good,
            None,
        )
        .unwrap();

        // first device
        let stage = connect(&mut a.c, &net, &a.s, URL, &code, "desk").unwrap();
        assert_eq!(stage, STAGE_CREATE);
        assert!(connect(&mut a.c, &net, &a.s, URL, &code, "desk").is_err());
        assert!(create_key(&mut a.c, &net, &a.s, FAST, "too short").is_err());
        let recovery = create_key(&mut a.c, &net, &a.s, FAST, PASS).unwrap();
        assert!(VaultKey::from_recovery_code(&recovery).is_ok());
        let r = sync_once(&mut a.c, &net, &a.s).unwrap();
        assert!(r.pushed > 0, "{r:?}");
        assert_eq!(status(&a.c).unwrap().pending, 0);
        assert!(status(&a.c).unwrap().last_sync_at.is_some());

        // second device: pairing code, wrong then right passphrase
        let pairing = add_device(&a.c, &net, &a.s).unwrap();
        let mut b = device();
        let stage = connect(&mut b.c, &net, &b.s, URL, &pairing.code, "laptop").unwrap();
        assert_eq!(stage, STAGE_UNLOCK);
        let wrong = unlock(&mut b.c, &net, &b.s, "not the passphrase at all").unwrap_err();
        assert!(wrong.to_string().contains("口令"), "{wrong}");
        unlock(&mut b.c, &net, &b.s, PASS).unwrap();
        sync_once(&mut b.c, &net, &b.s).unwrap();
        sync_once(&mut a.c, &net, &a.s).unwrap();
        assert_eq!(task_status(&b.c, &uid), task_status(&a.c, &uid));
        assert_eq!(list_names(&a.c), list_names(&b.c));
        assert_eq!(
            list_names(&a.c).len(),
            2,
            "both builtin lists kept, one renamed"
        );

        let progress_a = crate::services::study::snapshot(&a.c).unwrap().progress;
        let progress_b = crate::services::study::snapshot(&b.c).unwrap().progress;
        assert_eq!(progress_a, progress_b);
        let expected = progress_b[0].reviewed_at;
        crate::services::study::grade(
            &mut b.c,
            card_id,
            crate::services::study::Rating::Again,
            Some(expected),
        )
        .unwrap();
        sync_once(&mut b.c, &net, &b.s).unwrap();
        sync_once(&mut a.c, &net, &a.s).unwrap();
        assert_eq!(
            crate::services::study::snapshot(&a.c).unwrap().progress[0].lapses,
            1
        );

        // an edit on B reaches A and is not echoed back
        let before = task_status(&a.c, &uid);
        let bid: i64 =
            b.c.query_row("SELECT id FROM tasks WHERE uid = ?1", [&uid], |r| r.get(0))
                .unwrap();
        tasks::set_status(&b.c, bid, TaskStatus::Done).unwrap();
        assert!(status(&b.c).unwrap().pending > 0);
        sync_once(&mut b.c, &net, &b.s).unwrap();
        let r = sync_once(&mut a.c, &net, &a.s).unwrap();
        assert!(r.applied > 0, "{r:?}");
        assert_ne!(task_status(&a.c, &uid), before);
        assert_eq!(task_status(&a.c, &uid), task_status(&b.c, &uid));
        assert_eq!(
            status(&a.c).unwrap().pending,
            0,
            "applied rows are not echoed"
        );

        // concurrent edits of a synced setting: the later edit wins everywhere
        db::set_meta(&a.c, "day_cutoff", "03:00").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        db::set_meta(&b.c, "day_cutoff", "05:00").unwrap();
        sync_once(&mut a.c, &net, &a.s).unwrap();
        sync_once(&mut b.c, &net, &b.s).unwrap();
        sync_once(&mut a.c, &net, &a.s).unwrap();
        for c in [&a.c, &b.c] {
            assert_eq!(
                db::get_meta(c, "day_cutoff").unwrap().as_deref(),
                Some("05:00")
            );
            assert_eq!(status(c).unwrap().pending, 0);
        }

        // disabling keeps local data and stops capturing changes
        disable(&mut a.c, &a.s).unwrap();
        assert_eq!(status(&a.c).unwrap().stage, "off");
        assert!(a.s.get(TOKEN).unwrap().is_none());
        assert!(a.s.get(VAULT_KEY).unwrap().is_none());
        tasks::add(&mut a.c, NewTask::lc("2026-11-02", "1")).unwrap();
        assert_eq!(status(&a.c).unwrap().pending, 0);
        let n: i64 =
            a.c.query_row("SELECT count(*) FROM tasks", [], |r| r.get(0))
                .unwrap();
        assert_eq!(n, 2);
        assert!(sync_once(&mut a.c, &net, &a.s).is_err());
    }

    #[test]
    fn rejects_sync_before_setup_and_records_errors() {
        let (net, code) = server();
        let mut a = device();
        assert!(sync_once(&mut a.c, &net, &a.s).is_err());
        connect(&mut a.c, &net, &a.s, URL, &code, "desk").unwrap();
        assert!(unlock(&mut a.c, &net, &a.s, PASS).is_err(), "wrong stage");
        create_key(&mut a.c, &net, &a.s, FAST, PASS).unwrap();
        a.s.set(TOKEN, "forged").unwrap();
        let e = sync_once(&mut a.c, &net, &a.s).unwrap_err();
        assert!(e.to_string().contains("令牌"), "{e}");
        assert_eq!(status(&a.c).unwrap().last_error, Some(e.to_string()));
    }
}
