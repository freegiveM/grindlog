mod commands;
mod day;
mod db;
mod desktop;
mod error;
mod llm;
mod services;
mod study_generation;
mod sync;
mod worker;

use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Must come first: a second launch focuses the running window instead.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            desktop::show_main(app);
        }))
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(desktop::on_shortcut)
                .build(),
        )
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            let db_file = data_dir.join("data.db");
            let backup_dir = data_dir.join("backups");
            let mut conn = match db::open(&db_file) {
                Ok(conn) => conn,
                Err(e) => {
                    report_open_failure(app, &e);
                    return Ok(());
                }
            };
            services::lists::ensure_builtin(&mut conn)?;
            services::study::ensure_builtin(&conn)?;
            if let Err(e) = services::backup::daily(&conn, &backup_dir) {
                eprintln!("grindlog: daily backup failed: {e}");
            }
            let worker_db = db_file.clone();
            let sync_db = db_file.clone();
            let llm_config = llm::LlmConfig::load(app.path().app_config_dir().ok().as_deref());
            services::normalize::install(app.path().app_config_dir().ok().as_deref());
            let llm_client = Arc::new(llm::LlmClient::new(llm_config));
            app.manage(llm_client.clone());
            app.manage(commands::Db(Mutex::new(conn)));
            app.manage(commands::AppPaths {
                db_file,
                backup_dir,
            });

            desktop::setup_tray(app)?;
            if let Err(e) = desktop::register_shortcut(app.handle()) {
                eprintln!("grindlog: {e}");
            }
            let (wake_tx, wake_rx) = mpsc::channel();
            app.manage(desktop::ReminderWake(wake_tx));
            desktop::spawn_reminder(app.handle().clone(), wake_rx);
            let (jobs_tx, jobs_rx) = mpsc::channel();
            app.manage(worker::JobsWake(jobs_tx));
            worker::spawn(app.handle().clone(), worker_db, jobs_rx, llm_client);
            let sync_gate = sync::SyncGate::default();
            let (sync_tx, sync_rx) = mpsc::channel();
            app.manage(sync_gate.clone());
            app.manage(sync::SyncWake(sync_tx));
            sync::scheduler::spawn(app.handle().clone(), sync_db, sync_gate, sync_rx);
            Ok(())
        })
        .on_window_event(desktop::on_window_event)
        .invoke_handler(tauri::generate_handler![
            commands::today,
            commands::prepare_update,
            commands::study_snapshot,
            commands::study_import,
            commands::study_grade,
            commands::study_favorite,
            study_generation::study_generate,
            commands::study_export_pack,
            commands::llm_status,
            commands::list_tasks,
            commands::add_task,
            commands::update_task,
            commands::set_task_status,
            commands::delete_task,
            commands::overdue_count,
            commands::carry_over,
            commands::catalog_lookup,
            commands::catalog_search,
            commands::history_month,
            commands::history_search,
            commands::history_related,
            commands::list_problem_lists,
            commands::problem_list_items,
            commands::import_problem_list,
            commands::delete_problem_list,
            commands::list_reviews,
            commands::schedule_review,
            commands::reschedule_review,
            commands::complete_review,
            commands::delete_review,
            commands::app_info,
            commands::get_settings,
            commands::update_settings,
            commands::list_backups,
            commands::backup_now,
            commands::export_data,
            commands::export_csv,
            commands::export_markdown,
            commands::import_data,
            commands::stats_overview,
            commands::stats_year,
            commands::test_reminder,
            commands::galaxy_nodes,
            commands::galaxy_detail,
            sync::commands::sync_status,
            sync::commands::sync_connect,
            sync::commands::sync_create_key,
            sync::commands::sync_unlock,
            sync::commands::sync_now,
            sync::commands::sync_add_device,
            sync::commands::sync_disable,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                checkpoint_on_exit(app);
            }
        });
}

/// Shown instead of the main window when the database cannot be opened safely.
fn report_open_failure(app: &tauri::App, err: &error::AppError) {
    use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
    eprintln!("grindlog: {err}");
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.hide();
    }
    let handle = app.handle().clone();
    app.dialog()
        .message(format!(
            "{err}\n\n启动前的原始文件已复制到数据目录下的 backups\\preopen。"
        ))
        .title("Grindlog 没有打开数据")
        .kind(MessageDialogKind::Error)
        .show(move |_| handle.exit(1));
}

/// Closing the last connection would checkpoint, but `exit` never drops
/// managed state, so fold the WAL into data.db explicitly.
fn checkpoint_on_exit(app: &tauri::AppHandle) {
    let Some(db) = app.try_state::<commands::Db>() else {
        return;
    };
    let conn = db.0.lock().unwrap_or_else(|p| p.into_inner());
    if let Err(e) = db::checkpoint(&conn) {
        eprintln!("grindlog: exit checkpoint failed: {e}");
    }
}

#[cfg(test)]
mod live_llm;
