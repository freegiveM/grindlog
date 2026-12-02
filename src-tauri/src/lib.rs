mod commands;
mod day;
mod db;
mod desktop;
mod error;
mod services;

use std::sync::Mutex;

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
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let path = app.path().app_data_dir()?.join("data.db");
            let mut conn = db::open(&path)?;
            services::lists::ensure_builtin(&mut conn)?;
            app.manage(commands::Db(Mutex::new(conn)));

            desktop::setup_tray(app)?;
            if let Err(e) = desktop::register_shortcut(app.handle()) {
                eprintln!("grindlog: {e}");
            }
            Ok(())
        })
        .on_window_event(desktop::on_window_event)
        .invoke_handler(tauri::generate_handler![
            commands::today,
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
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
