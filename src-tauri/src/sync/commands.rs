//! Tauri commands for sync. Network work runs on a blocking thread with its
//! own connection, so the UI and the foreground connection never wait on it.

use std::path::PathBuf;

use grindlog_sync_proto::crypto::KdfParams;
use tauri::{AppHandle, Manager};

use super::client::Http;
use super::engine::{self, Pairing, Report, Status};
use super::scheduler::{self, SyncGate, SyncWake};
use super::secrets::Keyring;
use crate::commands::AppPaths;
use crate::db;
use crate::error::{AppError, AppResult};

fn ctx(app: &AppHandle) -> (PathBuf, SyncGate) {
    (
        app.state::<AppPaths>().db_file.clone(),
        app.state::<SyncGate>().inner().clone(),
    )
}

async fn blocking<T, F>(f: F) -> AppResult<T>
where
    T: Send + 'static,
    F: FnOnce() -> AppResult<T> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| AppError::Sync(e.to_string()))?
}

fn poke(app: &AppHandle) {
    if let Some(wake) = app.try_state::<SyncWake>() {
        wake.poke();
    }
}

fn default_device_name() -> String {
    std::env::var("COMPUTERNAME")
        .ok()
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| "Windows".into())
}

#[tauri::command]
pub async fn sync_status(app: AppHandle) -> AppResult<Status> {
    let (db_file, _) = ctx(&app);
    blocking(move || engine::status(&db::connect(&db_file)?)).await
}

/// Returns the next stage: `needs_create` or `needs_unlock`.
#[tauri::command]
pub async fn sync_connect(
    app: AppHandle,
    server_url: String,
    code: String,
    device_name: Option<String>,
) -> AppResult<String> {
    let (db_file, gate) = ctx(&app);
    let stage = blocking(move || {
        let _held = gate.hold();
        let url = engine::normalize_url(&server_url)?;
        let net = Http::new(&url)?;
        let name = device_name
            .map(|n| n.trim().to_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(default_device_name);
        engine::connect(
            &mut db::connect(&db_file)?,
            &net,
            &Keyring,
            &url,
            &code,
            &name,
        )
    })
    .await?;
    scheduler::notify(&app, None);
    Ok(stage)
}

/// First device. Returns the recovery code, shown once.
#[tauri::command]
pub async fn sync_create_key(app: AppHandle, passphrase: String) -> AppResult<String> {
    let (db_file, gate) = ctx(&app);
    let code = blocking(move || {
        let _held = gate.hold();
        let mut c = db::connect(&db_file)?;
        let net = Http::new(&engine::server_url(&c)?)?;
        engine::create_key(&mut c, &net, &Keyring, KdfParams::DEFAULT, &passphrase)
    })
    .await?;
    poke(&app);
    Ok(code)
}

#[tauri::command]
pub async fn sync_unlock(app: AppHandle, passphrase: String) -> AppResult<()> {
    let (db_file, gate) = ctx(&app);
    blocking(move || {
        let _held = gate.hold();
        let mut c = db::connect(&db_file)?;
        let net = Http::new(&engine::server_url(&c)?)?;
        engine::unlock(&mut c, &net, &Keyring, &passphrase)
    })
    .await?;
    poke(&app);
    Ok(())
}

#[tauri::command]
pub async fn sync_now(app: AppHandle) -> AppResult<Report> {
    let (db_file, gate) = ctx(&app);
    let result = blocking(move || scheduler::run_now(&db_file, &gate)).await;
    scheduler::notify(&app, result.as_ref().ok());
    result
}

#[tauri::command]
pub async fn sync_add_device(app: AppHandle) -> AppResult<Pairing> {
    let (db_file, gate) = ctx(&app);
    blocking(move || {
        let _held = gate.hold();
        let c = db::connect(&db_file)?;
        let net = Http::new(&engine::server_url(&c)?)?;
        engine::add_device(&c, &net, &Keyring)
    })
    .await
}

#[tauri::command]
pub async fn sync_disable(app: AppHandle) -> AppResult<()> {
    let (db_file, gate) = ctx(&app);
    blocking(move || {
        let _held = gate.hold();
        engine::disable(&mut db::connect(&db_file)?, &Keyring)
    })
    .await?;
    scheduler::notify(&app, None);
    Ok(())
}
