//! Key hierarchy and row encryption. See docs/sync.md「加密」.
//!
//! ```text
//! passphrase ─Argon2id─► KEK ─XChaCha20-Poly1305─► wraps the random vault key (VK)
//! VK ─HKDF-SHA256─► K_enc (row encryption) and K_id (row id blinding)
//! ```

use std::fmt;
use std::io::{Read, Write};

use argon2::{Algorithm, Argon2, Params};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};
use flate2::Compression;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use crate::b64::B64;
use crate::error::{ProtoError, Result, invalid};
use crate::wire::RowBody;

pub const KEY_LEN: usize = 32;
pub const RID_LEN: usize = 16;
pub const NONCE_LEN: usize = 24;
const TAG_LEN: usize = 16;
const SALT_LEN: usize = 16;
const CHECK_LEN: usize = 2;
const ROW_FORMAT: u8 = 1;
const ENVELOPE_FORMAT: u8 = 1;
/// Plaintext rows are padded to a multiple of this many bytes.
pub const PAD_BLOCK: usize = 256;
/// Largest serialized row body accepted (before compression).
pub const MAX_ROW_PLAIN: usize = 256 * 1024;
/// Bytes a sealed row adds on top of its padded plaintext.
pub const ROW_OVERHEAD: usize = 1 + NONCE_LEN + TAG_LEN;
/// Upper bound on Argon2 memory, so a hostile envelope cannot exhaust RAM.
const MAX_M_KIB: u32 = 256 * 1024;

type HmacSha256 = Hmac<Sha256>;

/// Fill an array from the OS random source.
pub fn random<const N: usize>() -> Result<[u8; N]> {
    let mut b = [0u8; N];
    getrandom::getrandom(&mut b).map_err(|_| ProtoError::Rng)?;
    Ok(b)
}

fn cipher(key: &[u8; KEY_LEN]) -> XChaCha20Poly1305 {
    XChaCha20Poly1305::new(Key::from_slice(key))
}

// ------------------------------------------------------------ vault key

/// The random key all row keys derive from. Never leaves the device unwrapped.
#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct VaultKey([u8; KEY_LEN]);

impl fmt::Debug for VaultKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("VaultKey(..)")
    }
}

impl VaultKey {
    pub fn generate() -> Result<Self> {
        Ok(Self(random()?))
    }

    pub fn from_bytes(bytes: [u8; KEY_LEN]) -> Self {
        Self(bytes)
    }

    pub fn as_bytes(&self) -> &[u8; KEY_LEN] {
        &self.0
    }

    /// VK plus a 2-byte checksum in Crockford Base32, groups of 5 joined by `-`.
    pub fn recovery_code(&self) -> String {
        let mut data = Zeroizing::new(self.0.to_vec());
        data.extend_from_slice(&recovery_check(&self.0));
        let code = Zeroizing::new(base32_encode(&data));
        code.as_bytes()
            .chunks(5)
            .map(|c| std::str::from_utf8(c).expect("base32 is ASCII"))
            .collect::<Vec<_>>()
            .join("-")
    }

    /// Accepts any case, spaces or dashes, and O/I/L typed for 0/1/1.
    pub fn from_recovery_code(code: &str) -> Result<Self> {
        let data = Zeroizing::new(
            base32_decode(code)
                .ok_or_else(|| invalid("recovery code contains invalid characters"))?,
        );
        if data.len() != KEY_LEN + CHECK_LEN {
            return Err(invalid("recovery code has the wrong length"));
        }
        let (key, check) = data.split_at(KEY_LEN);
        let vk = Self(key.try_into().expect("length checked"));
        if recovery_check(&vk.0).as_slice() != check {
            return Err(invalid("recovery code checksum mismatch"));
        }
        Ok(vk)
    }

    pub fn row_keys(&self) -> RowKeys {
        let hk = Hkdf::<Sha256>::new(None, &self.0);
        let mut keys = RowKeys {
            enc: [0; KEY_LEN],
            id: [0; KEY_LEN],
        };
        hk.expand(b"grindlog/v1/row-enc", &mut keys.enc)
            .expect("32 bytes is a valid HKDF output length");
        hk.expand(b"grindlog/v1/row-id", &mut keys.id)
            .expect("32 bytes is a valid HKDF output length");
        keys
    }
}

fn recovery_check(key: &[u8; KEY_LEN]) -> [u8; CHECK_LEN] {
    let d = Sha256::new()
        .chain_update(b"grindlog/v1/recovery")
        .chain_update(key)
        .finalize();
    [d[0], d[1]]
}

const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

fn base32_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len() * 8 / 5 + 1);
    let (mut buf, mut bits) = (0u32, 0u32);
    for &b in data {
        buf = (buf << 8) | u32::from(b);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(char::from(CROCKFORD[((buf >> bits) & 31) as usize]));
        }
        buf &= (1 << bits) - 1;
    }
    if bits > 0 {
        out.push(char::from(CROCKFORD[((buf << (5 - bits)) & 31) as usize]));
    }
    out
}

fn base32_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 5 / 8);
    let (mut buf, mut bits) = (0u32, 0u32);
    for ch in s.chars() {
        let v = match ch.to_ascii_uppercase() {
            '-' | ' ' | '\t' | '\r' | '\n' => continue,
            'O' => 0,
            'I' | 'L' => 1,
            c => CROCKFORD.iter().position(|&x| char::from(x) == c)? as u32,
        };
        buf = (buf << 5) | v;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    (buf == 0).then_some(out)
}

// ------------------------------------------------------------- row keys

#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct RowKeys {
    enc: [u8; KEY_LEN],
    id: [u8; KEY_LEN],
}

impl fmt::Debug for RowKeys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RowKeys(..)")
    }
}

impl RowKeys {
    /// Blinded row id: the server cannot recover the problem number or uid time.
    pub fn rid(&self, entity: &str, key: &str) -> [u8; RID_LEN] {
        let mut m =
            <HmacSha256 as Mac>::new_from_slice(&self.id).expect("HMAC accepts any key length");
        m.update(entity.as_bytes());
        m.update(&[0]);
        m.update(key.as_bytes());
        let full = m.finalize().into_bytes();
        let mut rid = [0u8; RID_LEN];
        rid.copy_from_slice(&full[..RID_LEN]);
        rid
    }

    /// `0x01 ‖ nonce ‖ AEAD(pad(deflate(json)))`, bound to `rid` and `vault_id`.
    pub fn seal(&self, vault_id: &str, body: &RowBody) -> Result<([u8; RID_LEN], Vec<u8>)> {
        let json = serde_json::to_vec(body).map_err(|e| invalid(format!("row body: {e}")))?;
        if json.len() > MAX_ROW_PLAIN {
            return Err(invalid("row body is too large"));
        }
        let rid = self.rid(&body.entity, &body.key);
        let frame = pad(&json)?;
        let nonce: [u8; NONCE_LEN] = random()?;
        let sealed = cipher(&self.enc)
            .encrypt(
                XNonce::from_slice(&nonce),
                Payload {
                    msg: &frame,
                    aad: &row_aad(vault_id, &rid),
                },
            )
            .map_err(|_| invalid("row encryption failed"))?;
        let mut ct = Vec::with_capacity(1 + NONCE_LEN + sealed.len());
        ct.push(ROW_FORMAT);
        ct.extend_from_slice(&nonce);
        ct.extend_from_slice(&sealed);
        Ok((rid, ct))
    }

    pub fn open(&self, vault_id: &str, rid: &[u8], ct: &[u8]) -> Result<RowBody> {
        if ct.len() < ROW_OVERHEAD {
            return Err(ProtoError::Decrypt);
        }
        if ct[0] != ROW_FORMAT {
            return Err(ProtoError::Unsupported(ct[0]));
        }
        let rid: [u8; RID_LEN] = rid
            .try_into()
            .map_err(|_| invalid("row id must be 16 bytes"))?;
        let (nonce, sealed) = ct[1..].split_at(NONCE_LEN);
        let frame = cipher(&self.enc)
            .decrypt(
                XNonce::from_slice(nonce),
                Payload {
                    msg: sealed,
                    aad: &row_aad(vault_id, &rid),
                },
            )
            .map_err(|_| ProtoError::Decrypt)?;
        let json = unpad(&frame)?;
        let body: RowBody =
            serde_json::from_slice(&json).map_err(|e| invalid(format!("row body: {e}")))?;
        if self.rid(&body.entity, &body.key) != rid {
            return Err(invalid("row id does not match its content"));
        }
        Ok(body)
    }
}

fn row_aad(vault_id: &str, rid: &[u8; RID_LEN]) -> Vec<u8> {
    let mut a = Vec::with_capacity(40 + vault_id.len());
    a.extend_from_slice(b"grindlog-sync/v1/row\0");
    a.push(ROW_FORMAT);
    a.extend_from_slice(rid);
    a.extend_from_slice(vault_id.as_bytes());
    a
}

fn io_err(e: std::io::Error) -> ProtoError {
    invalid(format!("compression: {e}"))
}

/// `len:u32le ‖ deflate ‖ zeros`, padded to a multiple of [`PAD_BLOCK`].
fn pad(json: &[u8]) -> Result<Vec<u8>> {
    let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
    enc.write_all(json).map_err(io_err)?;
    let z = enc.finish().map_err(io_err)?;
    let total = (4 + z.len()).div_ceil(PAD_BLOCK) * PAD_BLOCK;
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&(z.len() as u32).to_le_bytes());
    out.extend_from_slice(&z);
    out.resize(total, 0);
    Ok(out)
}

fn unpad(frame: &[u8]) -> Result<Vec<u8>> {
    let bad = || invalid("row padding is malformed");
    if frame.len() < 4 || !frame.len().is_multiple_of(PAD_BLOCK) {
        return Err(bad());
    }
    let n = u32::from_le_bytes([frame[0], frame[1], frame[2], frame[3]]) as usize;
    let end = n
        .checked_add(4)
        .filter(|&e| e <= frame.len())
        .ok_or_else(bad)?;
    if frame[end..].iter().any(|&b| b != 0) {
        return Err(bad());
    }
    let mut out = Vec::new();
    DeflateDecoder::new(&frame[4..end])
        .take(MAX_ROW_PLAIN as u64 + 1)
        .read_to_end(&mut out)
        .map_err(|_| bad())?;
    if out.len() > MAX_ROW_PLAIN {
        return Err(invalid("row body is too large"));
    }
    Ok(out)
}

// --------------------------------------------------------- key envelope

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KdfParams {
    pub m_kib: u32,
    pub t: u32,
    pub p: u32,
}

impl KdfParams {
    /// Argon2id, 64 MiB, 3 passes, 1 lane.
    pub const DEFAULT: Self = Self {
        m_kib: 64 * 1024,
        t: 3,
        p: 1,
    };

    fn check(&self) -> Result<()> {
        let ok = (1..=4).contains(&self.p)
            && (1..=10).contains(&self.t)
            && self.m_kib >= 8 * self.p
            && self.m_kib <= MAX_M_KIB;
        if ok {
            Ok(())
        } else {
            Err(invalid("key derivation parameters out of range"))
        }
    }

    fn derive(&self, passphrase: &str, salt: &[u8]) -> Result<Zeroizing<[u8; KEY_LEN]>> {
        self.check()?;
        let params = Params::new(self.m_kib, self.t, self.p, Some(KEY_LEN))
            .map_err(|e| invalid(format!("argon2: {e}")))?;
        let mut kek = Zeroizing::new([0u8; KEY_LEN]);
        Argon2::new(Algorithm::Argon2id, argon2::Version::V0x13, params)
            .hash_password_into(passphrase.as_bytes(), salt, &mut kek[..])
            .map_err(|e| invalid(format!("argon2: {e}")))?;
        Ok(kek)
    }
}

/// The vault key wrapped by the passphrase. Stored on the server as-is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyEnvelope {
    pub v: u8,
    pub kdf: KdfParams,
    pub salt: B64,
    pub nonce: B64,
    pub ct: B64,
}

impl KeyEnvelope {
    pub fn seal(vk: &VaultKey, passphrase: &str, vault_id: &str, kdf: KdfParams) -> Result<Self> {
        let salt: [u8; SALT_LEN] = random()?;
        let nonce: [u8; NONCE_LEN] = random()?;
        let kek = kdf.derive(passphrase, &salt)?;
        let ct = cipher(&kek)
            .encrypt(
                XNonce::from_slice(&nonce),
                Payload {
                    msg: vk.as_bytes(),
                    aad: &envelope_aad(vault_id, &kdf),
                },
            )
            .map_err(|_| invalid("key wrapping failed"))?;
        Ok(Self {
            v: ENVELOPE_FORMAT,
            kdf,
            salt: B64(salt.to_vec()),
            nonce: B64(nonce.to_vec()),
            ct: B64(ct),
        })
    }

    pub fn open(&self, passphrase: &str, vault_id: &str) -> Result<VaultKey> {
        if self.v != ENVELOPE_FORMAT {
            return Err(ProtoError::Unsupported(self.v));
        }
        if self.salt.0.len() != SALT_LEN || self.nonce.0.len() != NONCE_LEN {
            return Err(invalid("key envelope is malformed"));
        }
        let kek = self.kdf.derive(passphrase, &self.salt.0)?;
        let key = Zeroizing::new(
            cipher(&kek)
                .decrypt(
                    XNonce::from_slice(&self.nonce.0),
                    Payload {
                        msg: &self.ct.0,
                        aad: &envelope_aad(vault_id, &self.kdf),
                    },
                )
                .map_err(|_| ProtoError::Unwrap)?,
        );
        let bytes: [u8; KEY_LEN] = key.as_slice().try_into().map_err(|_| ProtoError::Unwrap)?;
        Ok(VaultKey(bytes))
    }
}

fn envelope_aad(vault_id: &str, kdf: &KdfParams) -> Vec<u8> {
    let mut a = b"grindlog-sync/v1/envelope\0".to_vec();
    a.push(ENVELOPE_FORMAT);
    for n in [kdf.m_kib, kdf.t, kdf.p] {
        a.extend_from_slice(&n.to_le_bytes());
    }
    a.extend_from_slice(vault_id.as_bytes());
    a
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const FAST: KdfParams = KdfParams {
        m_kib: 64,
        t: 1,
        p: 1,
    };
    const PASS: &str = "correct horse battery staple";

    fn body(key: &str) -> RowBody {
        RowBody {
            entity: "task".into(),
            key: key.into(),
            version: "0000000001000.0000.abcdef01".into(),
            deleted: false,
            data: json!({"day": "2026-12-04", "note": "双指针"}),
        }
    }

    #[test]
    fn recovery_code_round_trips_and_catches_typos() {
        let vk = VaultKey::generate().unwrap();
        let code = vk.recovery_code();
        assert_eq!(code.len(), 55 + 10, "{code}");
        let loose = code.to_lowercase().replace('-', " ");
        assert_eq!(
            VaultKey::from_recovery_code(&loose).unwrap().as_bytes(),
            vk.as_bytes()
        );

        let fixed = VaultKey::from_bytes([7; KEY_LEN]);
        let code = fixed.recovery_code();
        let lookalike = code.replace('0', "O").replace('1', "l");
        assert_eq!(
            VaultKey::from_recovery_code(&lookalike).unwrap().as_bytes(),
            fixed.as_bytes()
        );
        let mut chars: Vec<char> = code.chars().collect();
        chars[0] = if chars[0] == 'A' { 'B' } else { 'A' };
        let typo: String = chars.into_iter().collect();
        assert!(VaultKey::from_recovery_code(&typo).is_err());
        assert!(VaultKey::from_recovery_code(&code[..code.len() - 6]).is_err());
        assert!(VaultKey::from_recovery_code("UUUU").is_err());
    }

    #[test]
    fn envelope_opens_only_with_the_right_passphrase_and_vault() {
        let vk = VaultKey::from_bytes([9; KEY_LEN]);
        let env = KeyEnvelope::seal(&vk, PASS, "vault-a", FAST).unwrap();
        let env: KeyEnvelope = serde_json::from_str(&serde_json::to_string(&env).unwrap()).unwrap();
        assert_eq!(env.open(PASS, "vault-a").unwrap().as_bytes(), vk.as_bytes());
        assert!(matches!(
            env.open("wrong", "vault-a"),
            Err(ProtoError::Unwrap)
        ));
        assert!(env.open(PASS, "vault-b").is_err());

        let mut t = env.clone();
        t.kdf.t = 2;
        assert!(t.open(PASS, "vault-a").is_err());
        let mut t = env.clone();
        t.ct.0[0] ^= 1;
        assert!(t.open(PASS, "vault-a").is_err());
        let mut t = env.clone();
        t.kdf.m_kib = 1 << 22;
        assert!(matches!(
            t.open(PASS, "vault-a"),
            Err(ProtoError::Invalid(_))
        ));
        let mut t = env;
        t.v = 2;
        assert!(matches!(
            t.open(PASS, "vault-a"),
            Err(ProtoError::Unsupported(2))
        ));
    }

    #[test]
    fn envelope_with_default_params() {
        let vk = VaultKey::generate().unwrap();
        let env = KeyEnvelope::seal(&vk, PASS, "v", KdfParams::DEFAULT).unwrap();
        assert_eq!(env.open(PASS, "v").unwrap().as_bytes(), vk.as_bytes());
    }

    #[test]
    fn rows_round_trip_padded_and_bound_to_rid_and_vault() {
        let keys = VaultKey::from_bytes([3; KEY_LEN]).row_keys();
        let b = body("0193a1b2-0000-7000-8000-000000000001");
        let (rid, ct) = keys.seal("vault-a", &b).unwrap();
        assert_eq!(rid, keys.rid("task", &b.key));
        assert!((ct.len() - ROW_OVERHEAD).is_multiple_of(PAD_BLOCK));
        assert_eq!(keys.open("vault-a", &rid, &ct).unwrap(), b);
        assert_ne!(
            keys.seal("vault-a", &b).unwrap().1,
            ct,
            "fresh nonce each time"
        );

        assert!(keys.open("vault-b", &rid, &ct).is_err());
        assert!(
            keys.open("vault-a", &keys.rid("task", "other"), &ct)
                .is_err()
        );
        let stranger = VaultKey::from_bytes([4; KEY_LEN]).row_keys();
        assert!(stranger.open("vault-a", &rid, &ct).is_err());
        let mut bad = ct.clone();
        bad[40] ^= 1;
        assert!(matches!(
            keys.open("vault-a", &rid, &bad),
            Err(ProtoError::Decrypt)
        ));
        let mut bad = ct;
        bad[0] = 9;
        assert!(matches!(
            keys.open("vault-a", &rid, &bad),
            Err(ProtoError::Unsupported(9))
        ));
    }

    #[test]
    fn rids_separate_entities_and_keys() {
        let keys = VaultKey::from_bytes([3; KEY_LEN]).row_keys();
        assert_eq!(keys.rid("problem", "206"), keys.rid("problem", "206"));
        assert_ne!(keys.rid("problem", "206"), keys.rid("pattern", "206"));
        assert_ne!(keys.rid("ab", "c"), keys.rid("a", "bc"));
        let other = VaultKey::from_bytes([5; KEY_LEN]).row_keys();
        assert_ne!(keys.rid("problem", "206"), other.rid("problem", "206"));
    }

    #[test]
    fn padding_hides_small_size_differences_and_limits_apply() {
        let keys = VaultKey::from_bytes([3; KEY_LEN]).row_keys();
        let mut a = body("k1");
        a.data = json!({"note": "a"});
        let mut b = body("k2");
        b.data = json!({"note": "abcdefghijklmnopqrstuvwxyz"});
        assert_eq!(
            keys.seal("v", &a).unwrap().1.len(),
            keys.seal("v", &b).unwrap().1.len()
        );

        let mut long = body("k3");
        long.data = json!({"note": "x".repeat(100_000)});
        let (rid, ct) = keys.seal("v", &long).unwrap();
        assert!(ct.len() < 4096, "compressed: {}", ct.len());
        assert_eq!(keys.open("v", &rid, &ct).unwrap(), long);

        let mut huge = body("k4");
        huge.data = json!({"note": "x".repeat(MAX_ROW_PLAIN)});
        assert!(keys.seal("v", &huge).is_err());
    }
}
