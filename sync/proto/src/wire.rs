//! JSON types of the `/v1` HTTP API. Binary fields are base64url without padding.

use serde::{Deserialize, Serialize};

use crate::b64::B64;
use crate::crypto::KeyEnvelope;

pub const MAX_PUSH_ROWS: usize = 500;
pub const MAX_PUSH_BYTES: usize = 1 << 20;
pub const MAX_PULL_ROWS: usize = 1000;

/// Decrypted content of one synced row.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RowBody {
    pub entity: String,
    pub key: String,
    pub version: String,
    #[serde(default)]
    pub deleted: bool,
    #[serde(default)]
    pub data: serde_json::Value,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnrollRequest {
    pub code: String,
    pub device_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnrollResponse {
    pub device_id: String,
    pub token: String,
    pub vault_id: String,
    /// `None` for the first device: it creates the envelope and uploads it.
    pub key_envelope: Option<KeyEnvelope>,
    pub envelope_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultKeyResponse {
    pub key_envelope: Option<KeyEnvelope>,
    pub envelope_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PutVaultKeyRequest {
    pub key_envelope: KeyEnvelope,
    /// Version the client last saw; the server refuses to overwrite a newer one.
    pub base_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingResponse {
    pub code: String,
    pub expires_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushRow {
    pub rid: B64,
    /// Last server seq the client saw for this row; 0 for a new row.
    pub base_seq: i64,
    pub ct: B64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushRequest {
    pub rows: Vec<PushRow>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum PushOutcome {
    Stored { rid: B64, seq: i64 },
    Conflict { rid: B64, current_seq: i64 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushResponse {
    pub results: Vec<PushOutcome>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PulledRow {
    pub rid: B64,
    pub seq: i64,
    pub ct: B64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullResponse {
    pub rows: Vec<PulledRow>,
    pub next: i64,
    pub more: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorBody {
    pub error: String,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn push_outcomes_are_tagged() {
        let resp = PushResponse {
            results: vec![
                PushOutcome::Stored {
                    rid: B64(vec![1, 2, 3]),
                    seq: 7,
                },
                PushOutcome::Conflict {
                    rid: B64(vec![255]),
                    current_seq: 9,
                },
            ],
        };
        let v = serde_json::to_value(&resp).unwrap();
        assert_eq!(
            v,
            json!({"results": [
                {"status": "stored", "rid": "AQID", "seq": 7},
                {"status": "conflict", "rid": "_w", "current_seq": 9}
            ]})
        );
        assert_eq!(serde_json::from_value::<PushResponse>(v).unwrap(), resp);
    }

    #[test]
    fn bad_base64_is_rejected() {
        let r = serde_json::from_str::<PulledRow>(r#"{"rid":"a+b/","seq":1,"ct":""}"#);
        assert!(r.is_err());
    }

    #[test]
    fn row_body_defaults_and_missing_envelope() {
        let b: RowBody =
            serde_json::from_str(r#"{"entity":"task","key":"k","version":"v"}"#).unwrap();
        assert!(!b.deleted);
        assert!(b.data.is_null());
        let e: EnrollResponse = serde_json::from_str(
            r#"{"device_id":"d","token":"t","vault_id":"v","envelope_version":0}"#,
        )
        .unwrap();
        assert!(e.key_envelope.is_none());
    }
}
