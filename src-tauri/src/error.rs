use serde::{Serialize, Serializer};

/// Application-wide error. Serialized as a plain message so the frontend
/// receives a readable string from a rejected `invoke`.
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("{0} not found")]
    NotFound(&'static str),
    #[error("invalid input: {0}")]
    Invalid(String),
    /// Startup refused to touch data it could not read.
    #[error("{0}")]
    DataSafety(String),
    /// Sync failure, already phrased for the user.
    #[error("{0}")]
    Sync(String),
}

impl Serialize for AppError {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

pub type AppResult<T> = Result<T, AppError>;
