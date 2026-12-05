//! `/v1` HTTP transport. A trait, so the engine can be tested in-process.

use std::time::Duration;

use grindlog_sync_proto::wire::{
    EnrollRequest, EnrollResponse, ErrorBody, PairingResponse, PullResponse, PushRequest,
    PushResponse, PutVaultKeyRequest, VaultKeyResponse,
};
use reqwest::StatusCode;
use reqwest::blocking::{Client, RequestBuilder};
use serde::de::DeserializeOwned;

use crate::error::AppError;

/// Network failure, phrased for the user.
#[derive(Debug, thiserror::Error)]
pub enum NetError {
    #[error("连不上同步服务器：{0}")]
    Offline(String),
    #[error("这台设备的同步令牌无效或已被吊销")]
    Unauthorized,
    #[error("服务器拒绝：{0}")]
    Conflict(String),
    #[error("服务器上的旧数据已压缩，需要全量拉取")]
    Gone,
    #[error("同步服务器返回 {0}：{1}")]
    Status(u16, String),
    #[error("同步服务器的响应无法解析：{0}")]
    Protocol(String),
}

impl From<NetError> for AppError {
    fn from(e: NetError) -> Self {
        AppError::Sync(e.to_string())
    }
}

pub trait Transport {
    fn enroll(&self, req: &EnrollRequest) -> Result<EnrollResponse, NetError>;
    fn get_key(&self, token: &str) -> Result<VaultKeyResponse, NetError>;
    fn put_key(&self, token: &str, req: &PutVaultKeyRequest) -> Result<VaultKeyResponse, NetError>;
    fn pairing(&self, token: &str) -> Result<PairingResponse, NetError>;
    fn push(&self, token: &str, req: &PushRequest) -> Result<PushResponse, NetError>;
    fn pull(&self, token: &str, since: i64, limit: usize) -> Result<PullResponse, NetError>;
}

pub struct Http {
    base: String,
    client: Client,
}

impl Http {
    /// `base` is already normalized (`https://host`, no trailing slash).
    pub fn new(base: &str) -> Result<Self, NetError> {
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .user_agent(concat!("grindlog/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| NetError::Offline(e.to_string()))?;
        Ok(Self {
            base: base.to_owned(),
            client,
        })
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    fn send<T: DeserializeOwned>(&self, rb: RequestBuilder) -> Result<T, NetError> {
        let resp = rb
            .send()
            .map_err(|e| NetError::Offline(e.without_url().to_string()))?;
        let status = resp.status();
        if status.is_success() {
            return resp
                .json::<T>()
                .map_err(|e| NetError::Protocol(e.without_url().to_string()));
        }
        let msg = resp
            .json::<ErrorBody>()
            .map(|b| b.error)
            .unwrap_or_else(|_| status.canonical_reason().unwrap_or_default().to_owned());
        Err(match status {
            StatusCode::UNAUTHORIZED => NetError::Unauthorized,
            StatusCode::CONFLICT => NetError::Conflict(msg),
            StatusCode::GONE => NetError::Gone,
            StatusCode::TOO_MANY_REQUESTS => NetError::Status(429, "请求太频繁，稍后再试".into()),
            s => NetError::Status(s.as_u16(), msg),
        })
    }
}

impl Transport for Http {
    fn enroll(&self, req: &EnrollRequest) -> Result<EnrollResponse, NetError> {
        self.send(self.client.post(self.url("/v1/enroll")).json(req))
    }

    fn get_key(&self, token: &str) -> Result<VaultKeyResponse, NetError> {
        self.send(
            self.client
                .get(self.url("/v1/vault/key"))
                .bearer_auth(token),
        )
    }

    fn put_key(&self, token: &str, req: &PutVaultKeyRequest) -> Result<VaultKeyResponse, NetError> {
        self.send(
            self.client
                .put(self.url("/v1/vault/key"))
                .bearer_auth(token)
                .json(req),
        )
    }

    fn pairing(&self, token: &str) -> Result<PairingResponse, NetError> {
        self.send(self.client.post(self.url("/v1/pairing")).bearer_auth(token))
    }

    fn push(&self, token: &str, req: &PushRequest) -> Result<PushResponse, NetError> {
        self.send(
            self.client
                .post(self.url("/v1/push"))
                .bearer_auth(token)
                .json(req),
        )
    }

    fn pull(&self, token: &str, since: i64, limit: usize) -> Result<PullResponse, NetError> {
        self.send(
            self.client
                .get(self.url("/v1/pull"))
                .bearer_auth(token)
                .query(&[("since", since.to_string()), ("limit", limit.to_string())]),
        )
    }
}
