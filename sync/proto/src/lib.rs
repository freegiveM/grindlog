//! Grindlog sync protocol, shared by the desktop app and the server.
//! See `docs/sync.md`.
//!
//! * [`crypto`]: key hierarchy, key envelope, row encryption, recovery code
//! * [`hlc`]: hybrid logical clock versions for last-writer-wins merging
//! * [`wire`]: JSON types of the `/v1` HTTP API

pub mod b64;
pub mod crypto;
pub mod error;
pub mod hlc;
pub mod wire;

pub use error::{ProtoError, Result};
