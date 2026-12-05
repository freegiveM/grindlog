//! Desktop integration: tray icon, close-to-tray, global quick-entry shortcut
//! and the daily reminder. Single instance and window-state persistence are
//! plugins wired in `lib.rs`.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use chrono::Local;
use rusqlite::Connection;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{App, AppHandle, Emitter, Manager, Window, WindowEvent};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutEvent, ShortcutState};
use tauri_plugin_notification::NotificationExt;

use crate::commands::Db;
use crate::db;
use crate::error::AppResult;
use crate::services::reminder;
use crate::services::settings::{CLOSE_TO_TRAY_KEY, DEFAULT_SHORTCUT, SHORTCUT_KEY};

pub const MAIN_WINDOW: &str = "main";
/// Frontend event: open Today and focus the quick-entry bar.
pub const QUICK_ENTRY_EVENT: &str = "grindlog://quick-entry";

/// Longest uninterrupted sleep of the reminder thread. It only bounds drift
/// after system sleep or a clock change; such a wake-up just reads the clock.
const MAX_WAIT: Duration = Duration::from_secs(60 * 60);

/// Wakes the reminder thread so it re-plans after settings change.
pub struct ReminderWake(pub Sender<()>);

impl ReminderWake {
    pub fn poke(&self) {
        let _ = self.0.send(());
    }
}

/// Brings the main window to the front, restoring it from the tray if hidden.
pub fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(MAIN_WINDOW) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Shows the window and asks the frontend to focus quick entry.
pub fn quick_entry(app: &AppHandle) {
    show_main(app);
    let _ = app.emit(QUICK_ENTRY_EVENT, ());
}

/// Runs `f` on the shared connection; errors are logged and become `None`.
fn with_db<T>(app: &AppHandle, f: impl FnOnce(&Connection) -> AppResult<T>) -> Option<T> {
    let state = app.try_state::<Db>()?;
    let conn = state.0.lock().unwrap_or_else(|e| e.into_inner());
    f(&conn).map_err(|e| eprintln!("grindlog: {e}")).ok()
}

fn meta(app: &AppHandle, key: &str) -> Option<String> {
    with_db(app, |c| db::get_meta(c, key)).flatten()
}

pub fn setup_tray(app: &App) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "打开 Grindlog", true, None::<&str>)?;
    let quick = MenuItem::with_id(app, "quick", "快速打卡", true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &quick, &separator, &quit])?;

    let mut tray = TrayIconBuilder::with_id("main")
        .tooltip("Grindlog")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main(app),
            "quick" => quick_entry(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

/// Closing the main window hides it to the tray unless disabled in settings.
pub fn on_window_event(window: &Window, event: &WindowEvent) {
    let WindowEvent::CloseRequested { api, .. } = event else {
        return;
    };
    if window.label() != MAIN_WINDOW {
        return;
    }
    let to_tray = meta(window.app_handle(), CLOSE_TO_TRAY_KEY).is_none_or(|v| v != "0");
    if to_tray {
        api.prevent_close();
        let _ = window.hide();
        // Hidden to the tray: fold the WAL into data.db now.
        with_db(window.app_handle(), crate::db::checkpoint);
        if let Some(wake) = window.app_handle().try_state::<crate::sync::SyncWake>() {
            wake.poke();
        }
    }
}

pub fn on_shortcut(app: &AppHandle, _shortcut: &Shortcut, event: ShortcutEvent) {
    if event.state == ShortcutState::Pressed {
        quick_entry(app);
    }
}

/// Registers the configured quick-entry shortcut. A shortcut taken by another
/// app is reported, not fatal.
pub fn register_shortcut(app: &AppHandle) -> Result<String, String> {
    let accel = meta(app, SHORTCUT_KEY).unwrap_or_else(|| DEFAULT_SHORTCUT.into());
    let shortcuts = app.global_shortcut();
    shortcuts.unregister_all().map_err(|e| e.to_string())?;
    shortcuts
        .register(accel.as_str())
        .map_err(|e| format!("cannot register shortcut {accel}: {e}"))?;
    Ok(accel)
}

/// Shows a system notification; failures are logged, not fatal.
pub fn notify(app: &AppHandle, title: &str, body: &str) {
    if let Err(e) = app.notification().builder().title(title).body(body).show() {
        eprintln!("grindlog: notification failed: {e}");
    }
}

fn check_reminder(app: &AppHandle) {
    if let Some(Some(r)) = with_db(app, |c| reminder::due(c, Local::now().time())) {
        notify(app, &r.title, &r.body);
    }
}

/// Reminder thread. It sleeps until the configured time instead of polling:
/// with reminders off it never wakes up, otherwise at most once an hour
/// (see `MAX_WAIT`) plus once at the reminder time. `wake` re-plans it.
pub fn spawn_reminder(app: AppHandle, wake: Receiver<()>) {
    std::thread::spawn(move || {
        loop {
            let plan = match with_db(&app, |c| reminder::plan(c, Local::now().time())) {
                Some(Some(plan)) => plan,
                Some(None) => {
                    // Off: block until settings change.
                    if wake.recv().is_err() {
                        return;
                    }
                    continue;
                }
                None => match wake.recv_timeout(MAX_WAIT) {
                    Err(RecvTimeoutError::Disconnected) => return,
                    _ => continue,
                },
            };
            if plan.check_now {
                check_reminder(&app);
            }
            loop {
                let now = Local::now().naive_local();
                let target = reminder::next_fire(now, plan.time);
                let wait = (target - now).to_std().unwrap_or_default().min(MAX_WAIT);
                match wake.recv_timeout(wait) {
                    Ok(()) => break,
                    Err(RecvTimeoutError::Timeout) => {
                        if Local::now().naive_local() >= target {
                            check_reminder(&app);
                        }
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        }
    });
}
