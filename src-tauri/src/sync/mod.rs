//! Desktop side of multi-device sync. See docs/sync.md.
//!
//! * [`codec`]: local rows <-> sync bodies
//! * [`engine`]: enrollment, push / pull / merge
//! * [`client`]: `/v1` HTTP transport
//! * [`secrets`]: device token and vault key in the OS credential store
//! * [`scheduler`]: background thread, triggers and backoff
//! * [`commands`]: Tauri commands

pub mod client;
pub mod codec;
pub mod commands;
pub mod engine;
pub mod scheduler;
pub mod secrets;

pub use scheduler::{SyncGate, SyncWake};
