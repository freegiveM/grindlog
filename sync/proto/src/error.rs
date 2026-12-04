#[derive(Debug, thiserror::Error)]
pub enum ProtoError {
    #[error("wrong passphrase or damaged key envelope")]
    Unwrap,
    #[error("row could not be decrypted")]
    Decrypt,
    #[error("unsupported format version {0}")]
    Unsupported(u8),
    #[error("random source unavailable")]
    Rng,
    #[error("{0}")]
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, ProtoError>;

pub(crate) fn invalid(msg: impl Into<String>) -> ProtoError {
    ProtoError::Invalid(msg.into())
}
