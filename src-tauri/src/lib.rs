mod commands;
mod day;
mod db;
mod desktop;
mod error;
mod llm;
mod services;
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
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            let db_file = data_dir.join("data.db");
            let backup_dir = data_dir.join("backups");
            let mut conn = db::open(&db_file)?;
            services::lists::ensure_builtin(&mut conn)?;
            if let Err(e) = services::backup::daily(&conn, &backup_dir) {
                eprintln!("grindlog: daily backup failed: {e}");
            }
            let worker_db = db_file.clone();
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
            Ok(())
        })
        .on_window_event(desktop::on_window_event)
        .invoke_handler(tauri::generate_handler![
            commands::today,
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
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod live_llm;
