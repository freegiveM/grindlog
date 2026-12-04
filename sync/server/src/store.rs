//! Server storage: vaults, devices, encrypted rows, one-time codes and the audit log.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use grindlog_sync_proto::b64::{self, B64};
use grindlog_sync_proto::crypto::{KeyEnvelope, PAD_BLOCK, RID_LEN, ROW_OVERHEAD};
use grindlog_sync_proto::wire::{
    EnrollResponse, MAX_PULL_ROWS, MAX_PUSH_BYTES, MAX_PUSH_ROWS, PullResponse, PulledRow,
    PushOutcome, PushRow, VaultKeyResponse,
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use sha2::{Digest, Sha256};

pub const CODE_TTL_MS: i64 = 10 * 60 * 1000;
pub const AUDIT_RETENTION_MS: i64 = 180 * 24 * 3600 * 1000;
const MAX_ENVELOPE_JSON: usize = 4096;
const DEFAULT_PULL_ROWS: usize = 500;
const SCHEMA_VERSION: i64 = 1;
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

const SCHEMA: &str = "
CREATE TABLE vaults (
  id               TEXT PRIMARY KEY,
  key_envelope     TEXT,
  envelope_version INTEGER NOT NULL DEFAULT 0,
  next_seq         INTEGER NOT NULL DEFAULT 1,
  created_at       INTEGER NOT NULL
);
CREATE TABLE devices (
  id           TEXT PRIMARY KEY,
  vault_id     TEXT NOT NULL REFERENCES vaults(id),
  name         TEXT NOT NULL,
  token_hash   TEXT NOT NULL UNIQUE,
  created_at   INTEGER NOT NULL,
  last_seen_at INTEGER,
  revoked_at   INTEGER
);
CREATE TABLE rows (
  vault_id   TEXT NOT NULL,
  rid        BLOB NOT NULL,
  seq        INTEGER NOT NULL,
  ct         BLOB NOT NULL,
  size       INTEGER NOT NULL,
  device_id  TEXT NOT NULL,
  updated_at INTEGER NOT NULL,
  PRIMARY KEY (vault_id, rid)
) WITHOUT ROWID;
CREATE UNIQUE INDEX idx_rows_seq ON rows(vault_id, seq);
CREATE TABLE enroll_codes (
  code_hash  TEXT PRIMARY KEY,
  vault_id   TEXT NOT NULL REFERENCES vaults(id),
  kind       TEXT NOT NULL CHECK (kind IN ('enroll', 'pairing')),
  created_by TEXT,
  expires_at INTEGER NOT NULL,
  used_at    INTEGER
);
CREATE TABLE audit_log (
  id        INTEGER PRIMARY KEY,
  ts        INTEGER NOT NULL,
  vault_id  TEXT,
  device_id TEXT,
  action    TEXT NOT NULL,
  rows      INTEGER NOT NULL DEFAULT 0,
  bytes     INTEGER NOT NULL DEFAULT 0,
  ip        TEXT,
  status    TEXT NOT NULL
);
CREATE INDEX idx_audit_ts ON audit_log(ts);
";

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("unauthorized")]
    Unauthorized,
    #[error("{0}")]
    BadRequest(String),
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    NotFound(String),
    #[error("payload too large")]
    TooLarge,
    #[error("database schema v{0} is newer than this server (v1)")]
    NewerSchema(i64),
    #[error("random source unavailable")]
    Rng,
    #[error("database: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("serialization: {0}")]
    Json(#[from] serde_json::Error),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, StoreError>;

fn bad(msg: impl Into<String>) -> StoreError {
    StoreError::BadRequest(msg.into())
}

/// Short status recorded in the audit log.
pub fn outcome<T>(r: &Result<T>) -> &'static str {
    match r {
        Ok(_) => "ok",
        Err(StoreError::Unauthorized) => "unauthorized",
        Err(StoreError::BadRequest(_)) => "bad_request",
        Err(StoreError::Conflict(_)) => "conflict",
        Err(StoreError::NotFound(_)) => "not_found",
        Err(StoreError::TooLarge) => "too_large",
        Err(_) => "error",
    }
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn random<const N: usize>() -> Result<[u8; N]> {
    let mut b = [0u8; N];
    getrandom::getrandom(&mut b).map_err(|_| StoreError::Rng)?;
    Ok(b)
}

/// Random UUIDv4. Device ids must be random: the HLC node is their first 8 hex digits.
fn new_id() -> Result<String> {
    let mut b: [u8; 16] = random()?;
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &h[0..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..32]
    ))
}

/// `groups` blocks of 4 Crockford Base32 characters (5 bits each).
fn new_code(groups: usize) -> Result<String> {
    let raw: [u8; 16] = random()?;
    let chars: Vec<char> = raw
        .iter()
        .take(groups.min(4) * 4)
        .map(|b| char::from(ALPHABET[usize::from(b & 31)]))
        .collect();
    Ok(chars
        .chunks(4)
        .map(|c| c.iter().collect::<String>())
        .collect::<Vec<_>>()
        .join("-"))
}

fn normalize_code(code: &str) -> String {
    code.chars()
        .filter(|c| !matches!(c, '-' | ' ' | '\t'))
        .map(|c| match c.to_ascii_uppercase() {
            'O' => '0',
            'I' | 'L' => '1',
            c => c,
        })
        .collect()
}

fn sha_hex(s: &str) -> String {
    Sha256::digest(s.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn issue_code(
    conn: &Connection,
    vault_id: &str,
    kind: &str,
    created_by: Option<&str>,
    groups: usize,
) -> Result<(String, i64)> {
    let code = new_code(groups)?;
    let expires = now_ms() + CODE_TTL_MS;
    conn.execute(
        "INSERT INTO enroll_codes (code_hash, vault_id, kind, created_by, expires_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            sha_hex(&normalize_code(&code)),
            vault_id,
            kind,
            created_by,
            expires
        ],
    )?;
    Ok((code, expires))
}

fn envelope_of(conn: &Connection, vault_id: &str) -> Result<(Option<KeyEnvelope>, i64)> {
    let (raw, version): (Option<String>, i64) = conn.query_row(
        "SELECT key_envelope, envelope_version FROM vaults WHERE id = ?1",
        [vault_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok((raw.map(|s| serde_json::from_str(&s)).transpose()?, version))
}

fn check_push(rows: &[PushRow]) -> Result<()> {
    if rows.len() > MAX_PUSH_ROWS {
        return Err(StoreError::TooLarge);
    }
    if rows.iter().map(|r| r.ct.0.len()).sum::<usize>() > MAX_PUSH_BYTES {
        return Err(StoreError::TooLarge);
    }
    for r in rows {
        if r.rid.0.len() != RID_LEN {
            return Err(bad("rid must be 16 bytes"));
        }
        let padded = r.ct.0.len().saturating_sub(ROW_OVERHEAD);
        if padded == 0 || !padded.is_multiple_of(PAD_BLOCK) {
            return Err(bad("ciphertext has an invalid size"));
        }
        if r.base_seq < 0 {
            return Err(bad("base_seq must not be negative"));
        }
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub device_id: String,
    pub vault_id: String,
}

#[derive(Clone, Debug)]
pub struct DeviceInfo {
    pub id: String,
    pub vault_id: String,
    pub name: String,
    pub created_at: i64,
    pub last_seen_at: Option<i64>,
    pub revoked_at: Option<i64>,
}

#[derive(Clone, Debug)]
pub struct AuditRow {
    pub ts: i64,
    pub vault_id: Option<String>,
    pub device_id: Option<String>,
    pub action: String,
    pub rows: i64,
    pub bytes: i64,
    pub ip: Option<String>,
    pub status: String,
}

#[derive(Clone, Debug)]
pub struct Stats {
    pub vaults: i64,
    pub active_devices: i64,
    pub rows: i64,
    pub ct_bytes: i64,
    pub db_bytes: i64,
}

pub struct Store {
    conn: Connection,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent()
            && !dir.as_os_str().is_empty()
        {
            std::fs::create_dir_all(dir)?;
        }
        Self::init(Connection::open(path)?)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;",
        )?;
        let v: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        match v {
            0 => conn.execute_batch(&format!(
                "BEGIN; {SCHEMA} PRAGMA user_version = {SCHEMA_VERSION}; COMMIT;"
            ))?,
            SCHEMA_VERSION => {}
            v => return Err(StoreError::NewerSchema(v)),
        }
        Ok(Self { conn })
    }

    pub fn ping(&self) -> Result<()> {
        self.conn.query_row("SELECT 1", [], |_| Ok(()))?;
        Ok(())
    }

    /// Best effort: an audit failure never fails the request.
    pub fn audit(
        &self,
        vault: Option<&str>,
        device: Option<&str>,
        action: &str,
        (rows, bytes): (usize, usize),
        ip: Option<&str>,
        status: &str,
    ) {
        if let Err(e) = self.conn.execute(
            "INSERT INTO audit_log (ts, vault_id, device_id, action, rows, bytes, ip, status)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                now_ms(),
                vault,
                device,
                action,
                rows as i64,
                bytes as i64,
                ip,
                status
            ],
        ) {
            tracing::warn!(error = %e, action, "audit write failed");
        }
    }

    // ------------------------------------------------------------ admin

    /// New vault plus a one-time enroll code for its first device.
    pub fn create_vault(&mut self) -> Result<(String, String)> {
        let id = new_id()?;
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO vaults (id, created_at) VALUES (?1, ?2)",
            params![id, now_ms()],
        )?;
        let (code, _) = issue_code(&tx, &id, "enroll", None, 4)?;
        tx.commit()?;
        self.audit(Some(&id), None, "vault_create", (0, 0), None, "ok");
        Ok((id, code))
    }

    /// Fresh enroll code for an existing vault (e.g. every device was lost).
    pub fn issue_enroll_code(&self, vault_id: &str) -> Result<(String, i64)> {
        let exists: bool = self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM vaults WHERE id = ?1)",
            [vault_id],
            |r| r.get(0),
        )?;
        if !exists {
            return Err(StoreError::NotFound(format!("no vault {vault_id}")));
        }
        issue_code(&self.conn, vault_id, "enroll", None, 4)
    }

    pub fn devices(&self) -> Result<Vec<DeviceInfo>> {
        let mut st = self.conn.prepare(
            "SELECT id, vault_id, name, created_at, last_seen_at, revoked_at
             FROM devices ORDER BY created_at, id",
        )?;
        let rows = st
            .query_map([], |r| {
                Ok(DeviceInfo {
                    id: r.get(0)?,
                    vault_id: r.get(1)?,
                    name: r.get(2)?,
                    created_at: r.get(3)?,
                    last_seen_at: r.get(4)?,
                    revoked_at: r.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    pub fn revoke(&self, device_id: &str) -> Result<bool> {
        let n = self.conn.execute(
            "UPDATE devices SET revoked_at = ?1 WHERE id = ?2 AND revoked_at IS NULL",
            params![now_ms(), device_id],
        )?;
        if n > 0 {
            self.audit(None, Some(device_id), "revoke", (0, 0), None, "ok");
        }
        Ok(n > 0)
    }

    /// The newest `n` entries, oldest first.
    pub fn audit_tail(&self, n: usize) -> Result<Vec<AuditRow>> {
        let mut st = self.conn.prepare(
            "SELECT ts, vault_id, device_id, action, rows, bytes, ip, status
             FROM audit_log ORDER BY id DESC LIMIT ?1",
        )?;
        let mut rows = st
            .query_map([n as i64], |r| {
                Ok(AuditRow {
                    ts: r.get(0)?,
                    vault_id: r.get(1)?,
                    device_id: r.get(2)?,
                    action: r.get(3)?,
                    rows: r.get(4)?,
                    bytes: r.get(5)?,
                    ip: r.get(6)?,
                    status: r.get(7)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.reverse();
        Ok(rows)
    }

    pub fn backup(&self, out: &Path) -> Result<()> {
        let s = out
            .to_str()
            .ok_or_else(|| bad("backup path is not valid UTF-8"))?;
        self.conn.execute("VACUUM INTO ?1", [s])?;
        Ok(())
    }

    pub fn stats(&self) -> Result<Stats> {
        let (vaults, active_devices, rows, ct_bytes) = self.conn.query_row(
            "SELECT (SELECT count(*) FROM vaults),
                    (SELECT count(*) FROM devices WHERE revoked_at IS NULL),
                    (SELECT count(*) FROM rows),
                    (SELECT coalesce(sum(size), 0) FROM rows)",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;
        let pages: i64 = self.conn.query_row("PRAGMA page_count", [], |r| r.get(0))?;
        let size: i64 = self.conn.query_row("PRAGMA page_size", [], |r| r.get(0))?;
        Ok(Stats {
            vaults,
            active_devices,
            rows,
            ct_bytes,
            db_bytes: pages * size,
        })
    }

    /// Drop audit entries past retention and codes expired over a day ago.
    pub fn housekeeping(&self) -> Result<(usize, usize)> {
        let now = now_ms();
        let audit = self.conn.execute(
            "DELETE FROM audit_log WHERE ts < ?1",
            [now - AUDIT_RETENTION_MS],
        )?;
        let codes = self.conn.execute(
            "DELETE FROM enroll_codes WHERE expires_at < ?1",
            [now - 24 * 3600 * 1000],
        )?;
        Ok((audit, codes))
    }

    // -------------------------------------------------------------- api

    pub fn enroll(
        &mut self,
        code: &str,
        device_name: &str,
        ip: Option<&str>,
    ) -> Result<EnrollResponse> {
        let name = device_name.trim();
        if name.is_empty() || name.chars().count() > 64 {
            return Err(bad("device name must be 1-64 characters"));
        }
        let hash = sha_hex(&normalize_code(code));
        let now = now_ms();
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let found: Option<(String, i64, Option<i64>)> = tx
            .query_row(
                "SELECT vault_id, expires_at, used_at FROM enroll_codes WHERE code_hash = ?1",
                [&hash],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let vault_id = match found {
            Some((vault, expires, None)) if expires > now => vault,
            _ => {
                drop(tx);
                self.audit(None, None, "enroll", (0, 0), ip, "unauthorized");
                return Err(StoreError::Unauthorized);
            }
        };
        tx.execute(
            "UPDATE enroll_codes SET used_at = ?1 WHERE code_hash = ?2",
            params![now, hash],
        )?;
        let device_id = new_id()?;
        let token = b64::encode(&random::<32>()?);
        tx.execute(
            "INSERT INTO devices (id, vault_id, name, token_hash, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![device_id, vault_id, name, sha_hex(&token), now],
        )?;
        let (key_envelope, envelope_version) = envelope_of(&tx, &vault_id)?;
        tx.commit()?;
        self.audit(
            Some(&vault_id),
            Some(&device_id),
            "enroll",
            (0, 0),
            ip,
            "ok",
        );
        Ok(EnrollResponse {
            device_id,
            token,
            vault_id,
            key_envelope,
            envelope_version,
        })
    }

    pub fn auth(&self, token: Option<&str>, ip: Option<&str>) -> Result<Session> {
        let found = match token {
            Some(t) => self
                .conn
                .query_row(
                    "SELECT id, vault_id FROM devices WHERE token_hash = ?1 AND revoked_at IS NULL",
                    [sha_hex(t)],
                    |r| {
                        Ok(Session {
                            device_id: r.get(0)?,
                            vault_id: r.get(1)?,
                        })
                    },
                )
                .optional()?,
            None => None,
        };
        match found {
            Some(s) => {
                self.conn.execute(
                    "UPDATE devices SET last_seen_at = ?1 WHERE id = ?2",
                    params![now_ms(), s.device_id],
                )?;
                Ok(s)
            }
            None => {
                self.audit(None, None, "auth", (0, 0), ip, "unauthorized");
                Err(StoreError::Unauthorized)
            }
        }
    }

    pub fn envelope(&self, s: &Session) -> Result<VaultKeyResponse> {
        let (key_envelope, envelope_version) = envelope_of(&self.conn, &s.vault_id)?;
        Ok(VaultKeyResponse {
            key_envelope,
            envelope_version,
        })
    }

    /// Replace the envelope only if the client saw the current version.
    pub fn put_envelope(
        &self,
        s: &Session,
        env: &KeyEnvelope,
        base_version: i64,
        ip: Option<&str>,
    ) -> Result<i64> {
        let r = (|| {
            let json = serde_json::to_string(env)?;
            if json.len() > MAX_ENVELOPE_JSON {
                return Err(StoreError::TooLarge);
            }
            let n = self.conn.execute(
                "UPDATE vaults SET key_envelope = ?1, envelope_version = envelope_version + 1
                 WHERE id = ?2 AND envelope_version = ?3",
                params![json, s.vault_id, base_version],
            )?;
            if n == 0 {
                return Err(StoreError::Conflict(
                    "the key envelope changed on the server; fetch it first".into(),
                ));
            }
            Ok(base_version + 1)
        })();
        self.audit(
            Some(&s.vault_id),
            Some(&s.device_id),
            "put_key",
            (0, 0),
            ip,
            outcome(&r),
        );
        r
    }

    /// One-time pairing code for adding another device to the vault.
    pub fn pairing(&self, s: &Session, ip: Option<&str>) -> Result<(String, i64)> {
        let r = (|| {
            if envelope_of(&self.conn, &s.vault_id)?.0.is_none() {
                return Err(StoreError::Conflict(
                    "upload the key envelope before pairing".into(),
                ));
            }
            issue_code(&self.conn, &s.vault_id, "pairing", Some(&s.device_id), 2)
        })();
        self.audit(
            Some(&s.vault_id),
            Some(&s.device_id),
            "pairing",
            (0, 0),
            ip,
            outcome(&r),
        );
        r
    }

    pub fn push(
        &mut self,
        s: &Session,
        rows: &[PushRow],
        ip: Option<&str>,
    ) -> Result<Vec<PushOutcome>> {
        let bytes = rows.iter().map(|r| r.ct.0.len()).sum();
        let r = self.push_inner(s, rows);
        self.audit(
            Some(&s.vault_id),
            Some(&s.device_id),
            "push",
            (rows.len(), bytes),
            ip,
            outcome(&r),
        );
        r
    }

    fn push_inner(&mut self, s: &Session, rows: &[PushRow]) -> Result<Vec<PushOutcome>> {
        check_push(rows)?;
        let now = now_ms();
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut next: i64 = tx.query_row(
            "SELECT next_seq FROM vaults WHERE id = ?1",
            [&s.vault_id],
            |r| r.get(0),
        )?;
        let mut out = Vec::with_capacity(rows.len());
        {
            let mut current =
                tx.prepare_cached("SELECT seq FROM rows WHERE vault_id = ?1 AND rid = ?2")?;
            let mut upsert = tx.prepare_cached(
                "INSERT INTO rows (vault_id, rid, seq, ct, size, device_id, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(vault_id, rid) DO UPDATE SET
                   seq = excluded.seq, ct = excluded.ct, size = excluded.size,
                   device_id = excluded.device_id, updated_at = excluded.updated_at",
            )?;
            for r in rows {
                let seq_now: i64 = current
                    .query_row(params![s.vault_id, r.rid.0], |x| x.get(0))
                    .optional()?
                    .unwrap_or(0);
                if seq_now != r.base_seq {
                    out.push(PushOutcome::Conflict {
                        rid: r.rid.clone(),
                        current_seq: seq_now,
                    });
                    continue;
                }
                let seq = next;
                next += 1;
                upsert.execute(params![
                    s.vault_id,
                    r.rid.0,
                    seq,
                    r.ct.0,
                    r.ct.0.len() as i64,
                    s.device_id,
                    now
                ])?;
                out.push(PushOutcome::Stored {
                    rid: r.rid.clone(),
                    seq,
                });
            }
        }
        tx.execute(
            "UPDATE vaults SET next_seq = ?1 WHERE id = ?2",
            params![next, s.vault_id],
        )?;
        tx.commit()?;
        Ok(out)
    }

    pub fn pull(
        &self,
        s: &Session,
        since: i64,
        limit: Option<usize>,
        ip: Option<&str>,
    ) -> Result<PullResponse> {
        let r = self.pull_inner(s, since, limit);
        let counts = r.as_ref().map_or((0, 0), |p| {
            (
                p.rows.len(),
                p.rows.iter().map(|x| x.ct.0.len()).sum::<usize>(),
            )
        });
        self.audit(
            Some(&s.vault_id),
            Some(&s.device_id),
            "pull",
            counts,
            ip,
            outcome(&r),
        );
        r
    }

    fn pull_inner(&self, s: &Session, since: i64, limit: Option<usize>) -> Result<PullResponse> {
        if since < 0 {
            return Err(bad("since must not be negative"));
        }
        let limit = limit.unwrap_or(DEFAULT_PULL_ROWS).clamp(1, MAX_PULL_ROWS);
        let mut st = self.conn.prepare_cached(
            "SELECT rid, seq, ct FROM rows WHERE vault_id = ?1 AND seq > ?2 ORDER BY seq LIMIT ?3",
        )?;
        let mut rows = st
            .query_map(params![s.vault_id, since, (limit + 1) as i64], |r| {
                Ok(PulledRow {
                    rid: B64(r.get(0)?),
                    seq: r.get(1)?,
                    ct: B64(r.get(2)?),
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let more = rows.len() > limit;
        rows.truncate(limit);
        let next = rows.last().map_or(since, |r| r.seq);
        Ok(PullResponse { rows, next, more })
    }
}

#[cfg(test)]
mod tests {
    use grindlog_sync_proto::crypto::{KdfParams, VaultKey};

    use super::*;

    fn store() -> Store {
        Store::open_in_memory().unwrap()
    }

    fn device(s: &mut Store) -> (EnrollResponse, Session) {
        let (_, code) = s.create_vault().unwrap();
        let e = s.enroll(&code, "desk", None).unwrap();
        let sess = s.auth(Some(&e.token), None).unwrap();
        (e, sess)
    }

    fn row(tag: u8, base_seq: i64) -> PushRow {
        PushRow {
            rid: B64(vec![tag; RID_LEN]),
            base_seq,
            ct: B64(vec![tag; ROW_OVERHEAD + PAD_BLOCK]),
        }
    }

    #[test]
    fn codes_are_single_use_normalised_and_expire() {
        let mut s = store();
        let (vault, code) = s.create_vault().unwrap();
        assert_eq!(code.len(), 19, "{code}");
        let loose = code
            .to_lowercase()
            .replace('-', " ")
            .replace('0', "o")
            .replace('1', "l");
        let e = s.enroll(&loose, " desk ", Some("1.2.3.4")).unwrap();
        assert_eq!(e.vault_id, vault);
        assert!(e.key_envelope.is_none());
        assert_eq!(e.envelope_version, 0);
        assert!(matches!(
            s.enroll(&code, "again", None),
            Err(StoreError::Unauthorized)
        ));

        let (late, _) = s.issue_enroll_code(&vault).unwrap();
        s.conn
            .execute(
                "UPDATE enroll_codes SET expires_at = 0 WHERE used_at IS NULL",
                [],
            )
            .unwrap();
        assert!(matches!(
            s.enroll(&late, "late", None),
            Err(StoreError::Unauthorized)
        ));
        assert!(matches!(
            s.enroll("nope", "x", None),
            Err(StoreError::Unauthorized)
        ));
        assert!(matches!(
            s.enroll(&code, "  ", None),
            Err(StoreError::BadRequest(_))
        ));
        assert!(matches!(
            s.issue_enroll_code("missing"),
            Err(StoreError::NotFound(_))
        ));

        let names: Vec<String> = s.devices().unwrap().into_iter().map(|d| d.name).collect();
        assert_eq!(names, ["desk"]);
    }

    #[test]
    fn device_ids_are_random_uuid_v4() {
        let mut s = store();
        let (a, _) = device(&mut s);
        let (b, _) = device(&mut s);
        assert_eq!(a.device_id.len(), 36);
        assert_eq!(&a.device_id[14..15], "4");
        assert_ne!(a.device_id[..8], b.device_id[..8]);
    }

    #[test]
    fn tokens_authenticate_until_revoked() {
        let mut s = store();
        let (e, sess) = device(&mut s);
        assert_eq!(sess.device_id, e.device_id);
        assert!(matches!(s.auth(None, None), Err(StoreError::Unauthorized)));
        assert!(matches!(
            s.auth(Some("forged"), None),
            Err(StoreError::Unauthorized)
        ));
        assert!(s.revoke(&e.device_id).unwrap());
        assert!(!s.revoke(&e.device_id).unwrap());
        assert!(matches!(
            s.auth(Some(&e.token), None),
            Err(StoreError::Unauthorized)
        ));

        let log: Vec<(String, String)> = s
            .audit_tail(20)
            .unwrap()
            .into_iter()
            .map(|a| (a.action, a.status))
            .collect();
        assert!(log.contains(&("revoke".into(), "ok".into())), "{log:?}");
        assert!(
            log.contains(&("auth".into(), "unauthorized".into())),
            "{log:?}"
        );
    }

    #[test]
    fn envelope_updates_need_the_current_version_and_gate_pairing() {
        let mut s = store();
        let (_, sess) = device(&mut s);
        assert!(matches!(
            s.pairing(&sess, None),
            Err(StoreError::Conflict(_))
        ));

        let fast = KdfParams {
            m_kib: 64,
            t: 1,
            p: 1,
        };
        let env =
            KeyEnvelope::seal(&VaultKey::from_bytes([1; 32]), "pw", &sess.vault_id, fast).unwrap();
        assert_eq!(s.put_envelope(&sess, &env, 0, None).unwrap(), 1);
        assert!(matches!(
            s.put_envelope(&sess, &env, 0, None),
            Err(StoreError::Conflict(_))
        ));
        assert_eq!(s.envelope(&sess).unwrap().envelope_version, 1);

        let (code, _) = s.pairing(&sess, None).unwrap();
        assert_eq!(code.len(), 9, "{code}");
        let b = s.enroll(&code, "laptop", None).unwrap();
        assert_eq!(b.vault_id, sess.vault_id);
        assert_eq!(b.key_envelope, Some(env));
        assert_eq!(b.envelope_version, 1);
    }

    #[test]
    fn push_detects_conflicts_and_pull_pages_in_seq_order() {
        let mut s = store();
        let (_, a) = device(&mut s);
        let seqs: Vec<i64> = s
            .push(&a, &[row(1, 0), row(2, 0), row(3, 0)], None)
            .unwrap()
            .into_iter()
            .map(|o| match o {
                PushOutcome::Stored { seq, .. } => seq,
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(seqs, [1, 2, 3]);

        let res = s
            .push(&a, &[row(1, 0), row(2, 2), row(1, 1)], None)
            .unwrap();
        assert_eq!(
            res,
            [
                PushOutcome::Conflict {
                    rid: row(1, 0).rid,
                    current_seq: 1
                },
                PushOutcome::Stored {
                    rid: row(2, 0).rid,
                    seq: 4
                },
                PushOutcome::Stored {
                    rid: row(1, 0).rid,
                    seq: 5
                },
            ]
        );

        let p = s.pull(&a, 0, Some(2), None).unwrap();
        assert_eq!(p.rows.iter().map(|r| r.seq).collect::<Vec<_>>(), [3, 4]);
        assert!(p.more);
        assert_eq!(p.next, 4);
        let p = s.pull(&a, p.next, Some(2), None).unwrap();
        assert_eq!(p.rows.iter().map(|r| r.seq).collect::<Vec<_>>(), [5]);
        assert!(!p.more);
        assert_eq!(p.next, 5);
        let p = s.pull(&a, 5, None, None).unwrap();
        assert!(p.rows.is_empty() && !p.more);
        assert_eq!(p.next, 5);

        let (_, other) = device(&mut s);
        assert!(s.pull(&other, 0, None, None).unwrap().rows.is_empty());
        assert_eq!(
            s.push(&other, &[row(1, 0)], None).unwrap(),
            [PushOutcome::Stored {
                rid: row(1, 0).rid,
                seq: 1
            }]
        );
    }

    #[test]
    fn rejects_malformed_or_oversized_pushes() {
        let mut s = store();
        let (_, a) = device(&mut s);
        let mut short_rid = row(1, 0);
        short_rid.rid = B64(vec![1; 8]);
        let mut odd_ct = row(1, 0);
        odd_ct.ct = B64(vec![1; ROW_OVERHEAD + 100]);
        let mut negative = row(1, 0);
        negative.base_seq = -1;
        for r in [short_rid, odd_ct, negative] {
            assert!(matches!(
                s.push(&a, &[r], None),
                Err(StoreError::BadRequest(_))
            ));
        }
        let many: Vec<PushRow> = (0..=MAX_PUSH_ROWS).map(|i| row(i as u8, 0)).collect();
        assert!(matches!(s.push(&a, &many, None), Err(StoreError::TooLarge)));
        assert!(matches!(
            s.pull(&a, -1, None, None),
            Err(StoreError::BadRequest(_))
        ));
        assert!(
            s.pull(&a, 0, None, None).unwrap().rows.is_empty(),
            "nothing stored"
        );
    }

    #[test]
    fn housekeeping_backup_and_stats() {
        let mut s = store();
        let (_, a) = device(&mut s);
        s.push(&a, &[row(1, 0)], None).unwrap();
        s.conn.execute("UPDATE audit_log SET ts = 0", []).unwrap();
        s.conn
            .execute("UPDATE enroll_codes SET expires_at = 0", [])
            .unwrap();
        let (audit, codes) = s.housekeeping().unwrap();
        assert!(audit >= 2, "{audit}");
        assert_eq!(codes, 1);

        let st = s.stats().unwrap();
        assert_eq!((st.vaults, st.active_devices, st.rows), (1, 1, 1));
        assert_eq!(st.ct_bytes, (ROW_OVERHEAD + PAD_BLOCK) as i64);
        assert!(st.db_bytes > 0);

        let dir = std::env::temp_dir().join(format!("grindlog-sync-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("backup.db");
        s.backup(&out).unwrap();
        let copy = Store::open(&out).unwrap();
        assert_eq!(copy.stats().unwrap().rows, 1);
        drop(copy);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
