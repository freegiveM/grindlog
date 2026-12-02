//! Desktop integration: tray icon, close-to-tray, global quick-entry shortcut.
//! Single instance and window-state persistence are plugins wired in `lib.rs`.

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{App, AppHandle, Emitter, Manager, Window, WindowEvent};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutEvent, ShortcutState};

use crate::commands::Db;
use crate::db;
use crate::services::settings::{CLOSE_TO_TRAY_KEY, DEFAULT_SHORTCUT, SHORTCUT_KEY};

pub const MAIN_WINDOW: &str = "main";
/// Frontend event: open Today and focus the quick-entry bar.
pub const QUICK_ENTRY_EVENT: &str = "grindlog://quick-entry";

/// How often the reminder thread checks the clock.
const REMINDER_POLL: std::time::Duration = std::time::Duration::from_secs(60);

/// Shows a system notification; failures are logged, not fatal.
pub fn notify(app: &AppHandle, title: &str, body: &str) {
    use tauri_plugin_notification::NotificationExt;
    if let Err(e) = app.notification().builder().title(title).body(body).show() {
        eprintln!("grindlog: notification failed: {e}");
    }
}

/// Background thread that sends the daily reminder when it is due.
pub fn spawn_reminder(app: AppHandle) {
    std::thread::spawn(move || {
        loop {
            let due = match app.try_state::<Db>() {
                Some(state) => {
                    let conn = state.0.lock().unwrap_or_else(|e| e.into_inner());
                    crate::services::reminder::due(&conn, chrono::Local::now().time())
                }
                None => Ok(None),
            };
            match due {
                Ok(Some(r)) => notify(&app, &r.title, &r.body),
                Ok(None) => {}
                Err(e) => eprintln!("grindlog: reminder check failed: {e}"),
            }
            std::thread::sleep(REMINDER_POLL);
        }
    });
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

fn meta(app: &AppHandle, key: &str) -> Option<String> {
    let state = app.try_state::<Db>()?;
    let conn = state.0.lock().unwrap_or_else(|e| e.into_inner());
    db::get_meta(&conn, key).ok().flatten()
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
