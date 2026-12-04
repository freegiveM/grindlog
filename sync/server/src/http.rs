//! `/v1` HTTP API on top of [`Store`]. Listens on loopback behind Nginx (TLS).

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::rejection::JsonRejection;
use axum::extract::{DefaultBodyLimit, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, SecondsFormat};
use grindlog_sync_proto::wire::{
    EnrollRequest, EnrollResponse, ErrorBody, PairingResponse, PullResponse, PushRequest,
    PushResponse, PutVaultKeyRequest, VaultKeyResponse,
};
use serde::Deserialize;

use crate::store::{self, Store, StoreError};

pub const BODY_LIMIT: usize = 2 << 20;
const HOUSEKEEPING_EVERY: Duration = Duration::from_secs(6 * 3600);

#[derive(Clone)]
pub struct AppState {
    pub store: Arc<Mutex<Store>>,
}

impl AppState {
    pub fn new(store: Store) -> Self {
        Self {
            store: Arc::new(Mutex::new(store)),
        }
    }
}

pub struct ApiError(StatusCode, String);

impl ApiError {
    fn internal() -> Self {
        Self(StatusCode::INTERNAL_SERVER_ERROR, "internal error".into())
    }
}

impl From<StoreError> for ApiError {
    fn from(e: StoreError) -> Self {
        match e {
            StoreError::Unauthorized => Self(StatusCode::UNAUTHORIZED, "unauthorized".into()),
            StoreError::BadRequest(m) => Self(StatusCode::BAD_REQUEST, m),
            StoreError::Conflict(m) => Self(StatusCode::CONFLICT, m),
            StoreError::NotFound(m) => Self(StatusCode::NOT_FOUND, m),
            StoreError::TooLarge => Self(StatusCode::PAYLOAD_TOO_LARGE, "payload too large".into()),
            other => {
                tracing::error!(error = %other, "request failed");
                Self::internal()
            }
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(ErrorBody { error: self.1 })).into_response()
    }
}

type ApiResult<T> = Result<Json<T>, ApiError>;

/// Run blocking SQLite work off the async threads.
async fn call<T, F>(st: &AppState, f: F) -> Result<T, ApiError>
where
    T: Send + 'static,
    F: FnOnce(&mut Store) -> store::Result<T> + Send + 'static,
{
    let shared = st.store.clone();
    tokio::task::spawn_blocking(move || {
        let mut guard = shared.lock().unwrap_or_else(|p| p.into_inner());
        f(&mut guard)
    })
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "store task failed");
        ApiError::internal()
    })?
    .map_err(ApiError::from)
}

/// Defer a JSON body rejection so handlers can authenticate first; otherwise
/// unauthenticated callers would learn the body schema from 422 messages.
fn deferred_body<T>(r: Result<Json<T>, JsonRejection>) -> store::Result<T> {
    match r {
        Ok(Json(v)) => Ok(v),
        Err(e) if e.status() == StatusCode::PAYLOAD_TOO_LARGE => Err(StoreError::TooLarge),
        Err(_) => Err(StoreError::BadRequest("invalid request body".into())),
    }
}

fn bearer(h: &HeaderMap) -> Option<String> {
    h.get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
        .map(|t| t.trim().to_owned())
}

/// Set by Nginx; the server only listens on loopback, so it can be trusted.
fn real_ip(h: &HeaderMap) -> Option<String> {
    h.get("x-real-ip")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.chars().take(64).collect())
}

fn rfc3339(ms: i64) -> String {
    DateTime::from_timestamp_millis(ms)
        .map(|d| d.to_rfc3339_opts(SecondsFormat::Secs, true))
        .unwrap_or_default()
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/healthz", get(healthz))
        .route("/v1/enroll", post(enroll))
        .route("/v1/vault/key", get(get_key).put(put_key))
        .route("/v1/pairing", post(pairing))
        .route("/v1/push", post(push))
        .route("/v1/pull", get(pull))
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
        .with_state(state)
}

async fn healthz(State(st): State<AppState>) -> Result<&'static str, ApiError> {
    call(&st, |s| s.ping()).await?;
    Ok("ok")
}

async fn enroll(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<EnrollRequest>,
) -> ApiResult<EnrollResponse> {
    let ip = real_ip(&headers);
    call(&st, move |s| {
        s.enroll(&req.code, &req.device_name, ip.as_deref())
    })
    .await
    .map(Json)
}

async fn get_key(State(st): State<AppState>, headers: HeaderMap) -> ApiResult<VaultKeyResponse> {
    let (token, ip) = (bearer(&headers), real_ip(&headers));
    call(&st, move |s| {
        let sess = s.auth(token.as_deref(), ip.as_deref())?;
        s.envelope(&sess)
    })
    .await
    .map(Json)
}

async fn put_key(
    State(st): State<AppState>,
    headers: HeaderMap,
    payload: Result<Json<PutVaultKeyRequest>, JsonRejection>,
) -> ApiResult<VaultKeyResponse> {
    let (token, ip) = (bearer(&headers), real_ip(&headers));
    let req = deferred_body(payload);
    call(&st, move |s| {
        let sess = s.auth(token.as_deref(), ip.as_deref())?;
        let req = req?;
        let envelope_version =
            s.put_envelope(&sess, &req.key_envelope, req.base_version, ip.as_deref())?;
        Ok(VaultKeyResponse {
            key_envelope: Some(req.key_envelope),
            envelope_version,
        })
    })
    .await
    .map(Json)
}

async fn pairing(State(st): State<AppState>, headers: HeaderMap) -> ApiResult<PairingResponse> {
    let (token, ip) = (bearer(&headers), real_ip(&headers));
    call(&st, move |s| {
        let sess = s.auth(token.as_deref(), ip.as_deref())?;
        let (code, expires) = s.pairing(&sess, ip.as_deref())?;
        Ok(PairingResponse {
            code,
            expires_at: rfc3339(expires),
        })
    })
    .await
    .map(Json)
}

async fn push(
    State(st): State<AppState>,
    headers: HeaderMap,
    payload: Result<Json<PushRequest>, JsonRejection>,
) -> ApiResult<PushResponse> {
    let (token, ip) = (bearer(&headers), real_ip(&headers));
    let req = deferred_body(payload);
    call(&st, move |s| {
        let sess = s.auth(token.as_deref(), ip.as_deref())?;
        let req = req?;
        let results = s.push(&sess, &req.rows, ip.as_deref())?;
        Ok(PushResponse { results })
    })
    .await
    .map(Json)
}

#[derive(Deserialize)]
struct PullParams {
    #[serde(default)]
    since: i64,
    limit: Option<usize>,
}

async fn pull(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<PullParams>,
) -> ApiResult<PullResponse> {
    let (token, ip) = (bearer(&headers), real_ip(&headers));
    call(&st, move |s| {
        let sess = s.auth(token.as_deref(), ip.as_deref())?;
        s.pull(&sess, q.since, q.limit, ip.as_deref())
    })
    .await
    .map(Json)
}

/// Serve until SIGINT / SIGTERM; prune old audit entries and codes periodically.
pub async fn serve(state: AppState, listen: SocketAddr) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::bind(listen).await?;
    tracing::info!(%listen, "grindlog-sync listening");

    let hk = state.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(HOUSEKEEPING_EVERY);
        loop {
            tick.tick().await;
            if let Ok((audit, codes)) = call(&hk, |s| s.housekeeping()).await {
                tracing::info!(audit, codes, "housekeeping");
            }
        }
    });

    axum::serve(listener, router(state))
        .with_graceful_shutdown(shutdown())
        .await
}

async fn shutdown() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {}
        () = term => {}
    }
    tracing::info!("shutting down");
}

#[cfg(test)]
mod tests {
    use axum::body::{Body, to_bytes};
    use axum::http::Request;
    use grindlog_sync_proto::b64::B64;
    use grindlog_sync_proto::crypto::{KdfParams, KeyEnvelope, VaultKey};
    use grindlog_sync_proto::wire::{PushOutcome, PushRow, RowBody};
    use serde_json::{Value, json};
    use tower::ServiceExt;

    use super::*;

    const PASS: &str = "a long sync passphrase";

    async fn send(
        app: &Router,
        method: &str,
        uri: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut b = Request::builder().method(method).uri(uri);
        if let Some(t) = token {
            b = b.header(header::AUTHORIZATION, format!("Bearer {t}"));
        }
        let req = match body {
            Some(v) => b
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(v.to_string()))
                .unwrap(),
            None => b.body(Body::empty()).unwrap(),
        };
        let resp = app.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let v = serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()));
        (status, v)
    }

    #[tokio::test]
    async fn two_devices_share_encrypted_rows() {
        let state = AppState::new(Store::open_in_memory().unwrap());
        let (vault_id, code) = state.store.lock().unwrap().create_vault().unwrap();
        let app = router(state.clone());

        let (st, v) = send(&app, "GET", "/healthz", None, None).await;
        assert_eq!((st, v), (StatusCode::OK, json!("ok")));

        // first device
        let enroll_a = json!({"code": code.to_lowercase(), "device_name": "desk"});
        let (st, v) = send(&app, "POST", "/v1/enroll", None, Some(enroll_a.clone())).await;
        assert_eq!(st, StatusCode::OK, "{v}");
        let a: EnrollResponse = serde_json::from_value(v).unwrap();
        assert_eq!(a.vault_id, vault_id);
        assert!(a.key_envelope.is_none());
        let (st, _) = send(&app, "POST", "/v1/enroll", None, Some(enroll_a)).await;
        assert_eq!(st, StatusCode::UNAUTHORIZED, "code is single use");
        let (st, _) = send(&app, "POST", "/v1/pairing", Some(&a.token), None).await;
        assert_eq!(st, StatusCode::CONFLICT, "no envelope yet");

        let vk = VaultKey::generate().unwrap();
        let fast = KdfParams {
            m_kib: 64,
            t: 1,
            p: 1,
        };
        let env = KeyEnvelope::seal(&vk, PASS, &vault_id, fast).unwrap();
        let put = json!({"key_envelope": env, "base_version": 0});
        let (st, v) = send(
            &app,
            "PUT",
            "/v1/vault/key",
            Some(&a.token),
            Some(put.clone()),
        )
        .await;
        assert_eq!(st, StatusCode::OK, "{v}");
        assert_eq!(v["envelope_version"], 1);
        let (st, _) = send(&app, "PUT", "/v1/vault/key", Some(&a.token), Some(put)).await;
        assert_eq!(st, StatusCode::CONFLICT);

        // push one encrypted row
        let body = RowBody {
            entity: "problem".into(),
            key: "206".into(),
            version: "1733300000123.0000.abcdef01".into(),
            deleted: false,
            data: json!({"title": "反转链表", "difficulty": "easy"}),
        };
        let (rid, ct) = vk.row_keys().seal(&vault_id, &body).unwrap();
        let req = PushRequest {
            rows: vec![PushRow {
                rid: B64(rid.to_vec()),
                base_seq: 0,
                ct: B64(ct),
            }],
        };
        let (st, v) = send(
            &app,
            "POST",
            "/v1/push",
            Some(&a.token),
            Some(serde_json::to_value(&req).unwrap()),
        )
        .await;
        assert_eq!(st, StatusCode::OK, "{v}");
        let r: PushResponse = serde_json::from_value(v).unwrap();
        assert!(matches!(
            r.results.as_slice(),
            [PushOutcome::Stored { seq: 1, .. }]
        ));

        // second device joins by pairing code and decrypts the row
        let (st, v) = send(&app, "POST", "/v1/pairing", Some(&a.token), None).await;
        assert_eq!(st, StatusCode::OK, "{v}");
        let p: PairingResponse = serde_json::from_value(v).unwrap();
        assert!(p.expires_at.ends_with('Z'));
        let (st, v) = send(
            &app,
            "POST",
            "/v1/enroll",
            None,
            Some(json!({"code": p.code, "device_name": "laptop"})),
        )
        .await;
        assert_eq!(st, StatusCode::OK, "{v}");
        let b: EnrollResponse = serde_json::from_value(v).unwrap();
        let vk_b = b.key_envelope.unwrap().open(PASS, &b.vault_id).unwrap();

        let (st, v) = send(&app, "GET", "/v1/pull?since=0", Some(&b.token), None).await;
        assert_eq!(st, StatusCode::OK, "{v}");
        let pulled: PullResponse = serde_json::from_value(v).unwrap();
        assert_eq!((pulled.rows.len(), pulled.next, pulled.more), (1, 1, false));
        let row = &pulled.rows[0];
        assert_eq!(
            vk_b.row_keys()
                .open(&b.vault_id, &row.rid.0, &row.ct.0)
                .unwrap(),
            body
        );

        // auth failures
        let (st, v) = send(&app, "GET", "/v1/pull", None, None).await;
        assert_eq!(st, StatusCode::UNAUTHORIZED);
        assert_eq!(v, json!({"error": "unauthorized"}));
        state.store.lock().unwrap().revoke(&b.device_id).unwrap();
        let (st, _) = send(&app, "GET", "/v1/pull", Some(&b.token), None).await;
        assert_eq!(st, StatusCode::UNAUTHORIZED);
        let (st, _) = send(&app, "GET", "/v1/pull?since=-1", Some(&a.token), None).await;
        assert_eq!(st, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn authenticates_before_parsing_bodies() {
        let state = AppState::new(Store::open_in_memory().unwrap());
        let (_, code) = state.store.lock().unwrap().create_vault().unwrap();
        let app = router(state);
        let enroll = json!({"code": code, "device_name": "desk"});
        let (st, v) = send(&app, "POST", "/v1/enroll", None, Some(enroll)).await;
        assert_eq!(st, StatusCode::OK, "{v}");
        let a: EnrollResponse = serde_json::from_value(v).unwrap();

        let bad = json!({"nope": 1});
        let huge = json!({"rows": "a".repeat(BODY_LIMIT + 1)});
        for (method, uri) in [("POST", "/v1/push"), ("PUT", "/v1/vault/key")] {
            for body in [bad.clone(), huge.clone()] {
                let (st, v) = send(&app, method, uri, None, Some(body.clone())).await;
                assert_eq!(st, StatusCode::UNAUTHORIZED, "{uri} no token: {v}");
                let (st, _) = send(&app, method, uri, Some("forged"), Some(body)).await;
                assert_eq!(st, StatusCode::UNAUTHORIZED, "{uri} forged token");
            }
            let (st, v) = send(&app, method, uri, Some(&a.token), Some(bad.clone())).await;
            assert_eq!(st, StatusCode::BAD_REQUEST, "{uri}: {v}");
            assert_eq!(v, json!({"error": "invalid request body"}));
            let (st, _) = send(&app, method, uri, Some(&a.token), Some(huge.clone())).await;
            assert_eq!(st, StatusCode::PAYLOAD_TOO_LARGE, "{uri} oversized");
        }
    }
}
