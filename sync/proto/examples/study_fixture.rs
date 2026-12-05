//! Public deterministic test key; never use it for a real vault.
use grindlog_sync_proto::{b64, crypto::VaultKey, wire::RowBody};
use serde_json::json;

fn main() {
    let key = VaultKey::from_bytes([7; 32]);
    let vault = "00000000-0000-4000-8000-000000000007";
    if let Some(path) = std::env::args().nth(1) {
        let raw = std::fs::read_to_string(path).unwrap();
        let value: serde_json::Value = serde_json::from_str(&raw).unwrap();
        let rid = b64::decode(value["rid"].as_str().unwrap()).unwrap();
        let ct = b64::decode(value["ct"].as_str().unwrap()).unwrap();
        let body = key.row_keys().open(vault, &rid, &ct).unwrap();
        assert_eq!(serde_json::to_value(body).unwrap(), value["body"]);
        println!("JavaScript ciphertext verified by Rust");
        return;
    }
    let body = RowBody {
        entity: "study_progress".into(),
        key: "test/card".into(),
        version: "1700000000000.0000.00000007".into(),
        deleted: false,
        data: json!({"id":"test/card","reviews":1,"streak":1,"lapses":0,"ease":2.5,"intervalDays":1,"reviewedAt":1700000000000_i64,"dueAt":1700086400000_i64}),
    };
    let (rid, ct) = key.row_keys().seal(vault, &body).unwrap();
    println!(
        "{}",
        json!({"key":b64::encode(key.as_bytes()),"recovery":key.recovery_code(),"vault":vault,"body":body,"rid":b64::encode(&rid),"ct":b64::encode(&ct)})
    );
}
