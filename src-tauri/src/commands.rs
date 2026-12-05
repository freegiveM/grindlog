//! Thin Tauri command layer: lock the connection and delegate to services.

use std::path::PathBuf;
use std::sync::Mutex;

use rusqlite::Connection;
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, State};

use crate::desktop;
use crate::error::{AppError, AppResult};
use crate::services::{
    self,
    backup::{self, BackupInfo},
    catalog::{self, CatalogProblem},
    export,
    history::{self, DaySummary},
    jobs,
    lists::{self, ListItem, ListSummary, NewList},
    reviews::{self, ReviewView},
    settings::{self, Settings, SettingsPatch},
    stats::{self, StatsOverview},
    tasks::{self, NewTask, Status, TaskEdit, TaskView},
    transfer::{self, ImportSummary},
};
use crate::worker::JobsWake;

pub struct Db(pub Mutex<Connection>);

/// Files the app owns, resolved once at startup.
pub struct AppPaths {
    pub db_file: PathBuf,
    pub backup_dir: PathBuf,
}

impl Db {
    fn with<T>(&self, f: impl FnOnce(&mut Connection) -> AppResult<T>) -> AppResult<T> {
        let mut conn = self.0.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut conn)
    }
}

const CATALOG_LIMIT: usize = 8;

#[tauri::command]
pub fn today(db: State<Db>) -> AppResult<String> {
    db.with(|c| services::today(c))
}

// ---- tasks ----

#[tauri::command]
pub fn list_tasks(db: State<Db>, day: String) -> AppResult<Vec<TaskView>> {
    db.with(|c| tasks::list(c, &day))
}

/// Queue a statistics refresh after a task write has committed. Background
/// work must never fail a save, so errors are only logged.
fn stats_dirty(conn: &Connection) {
    if let Err(e) = jobs::stats_dirty(conn, chrono::Utc::now()) {
        eprintln!("grindlog: enqueue refresh_stats: {e}");
    }
    if let Err(e) = services::patterns::enqueue_missing(conn, chrono::Utc::now()) {
        eprintln!("grindlog: enqueue classify_problem: {e}");
    }
    if let Err(e) = services::normalize::enqueue_missing(conn, chrono::Utc::now()) {
        eprintln!("grindlog: enqueue normalize_topic: {e}");
    }
}

#[tauri::command]
pub fn add_task(db: State<Db>, wake: State<JobsWake>, input: NewTask) -> AppResult<TaskView> {
    let view = db.with(|c| {
        let view = tasks::add(c, input)?;
        stats_dirty(c);
        Ok(view)
    })?;
    wake.poke();
    Ok(view)
}

#[tauri::command]
pub fn update_task(
    db: State<Db>,
    wake: State<JobsWake>,
    id: i64,
    edit: TaskEdit,
) -> AppResult<TaskView> {
    let view = db.with(|c| {
        let view = tasks::update(c, id, edit)?;
        stats_dirty(c);
        Ok(view)
    })?;
    wake.poke();
    Ok(view)
}

#[tauri::command]
pub fn set_task_status(
    db: State<Db>,
    wake: State<JobsWake>,
    id: i64,
    status: Status,
) -> AppResult<TaskView> {
    let view = db.with(|c| {
        let view = tasks::set_status(c, id, status)?;
        stats_dirty(c);
        Ok(view)
    })?;
    wake.poke();
    Ok(view)
}

#[tauri::command]
pub fn delete_task(db: State<Db>, wake: State<JobsWake>, id: i64) -> AppResult<()> {
    db.with(|c| {
        tasks::remove(c, id)?;
        stats_dirty(c);
        Ok(())
    })?;
    wake.poke();
    Ok(())
}

#[tauri::command]
pub fn overdue_count(db: State<Db>, day: String) -> AppResult<i64> {
    db.with(|c| tasks::overdue_count(c, &day))
}

#[tauri::command]
pub fn carry_over(db: State<Db>, day: String) -> AppResult<usize> {
    db.with(|c| tasks::carry_over(c, &day))
}

// ---- catalog ----

#[tauri::command]
pub fn catalog_lookup(db: State<Db>, frontend_id: String) -> AppResult<Option<CatalogProblem>> {
    db.with(|c| catalog::lookup(c, &frontend_id))
}

#[tauri::command]
pub fn catalog_search(
    db: State<Db>,
    query: String,
    limit: Option<usize>,
) -> AppResult<Vec<CatalogProblem>> {
    db.with(|c| catalog::search(c, &query, limit.unwrap_or(CATALOG_LIMIT)))
}

// ---- history ----

#[tauri::command]
pub fn history_month(db: State<Db>, month: String) -> AppResult<Vec<DaySummary>> {
    db.with(|c| history::month(c, &month))
}

#[tauri::command]
pub fn history_search(db: State<Db>, query: String) -> AppResult<Vec<TaskView>> {
    db.with(|c| history::search(c, &query))
}

#[tauri::command]
pub fn history_related(db: State<Db>, task_id: i64) -> AppResult<Vec<TaskView>> {
    db.with(|c| history::related(c, task_id))
}

/// Sends a sample reminder so the user can check notifications work.
#[tauri::command]
pub fn test_reminder(app: AppHandle) {
    desktop::notify(&app, "Grindlog 提醒测试", "每日提醒会以这样的通知出现");
}

// ---- stats ----

#[tauri::command]
pub fn stats_overview(db: State<Db>) -> AppResult<StatsOverview> {
    db.with(|c| {
        let today = services::today(c)?;
        stats::overview(c, &today)
    })
}

#[tauri::command]
pub fn stats_year(db: State<Db>, year: i32) -> AppResult<Vec<DaySummary>> {
    db.with(|c| stats::year(c, year))
}

// ---- problem lists ----

#[tauri::command]
pub fn list_problem_lists(db: State<Db>) -> AppResult<Vec<ListSummary>> {
    db.with(|c| lists::list(c))
}

#[tauri::command]
pub fn problem_list_items(db: State<Db>, list_id: i64) -> AppResult<Vec<ListItem>> {
    db.with(|c| lists::items(c, list_id))
}

#[tauri::command]
pub fn import_problem_list(db: State<Db>, input: NewList) -> AppResult<ListSummary> {
    db.with(|c| lists::create(c, input))
}

#[tauri::command]
pub fn delete_problem_list(db: State<Db>, id: i64) -> AppResult<()> {
    db.with(|c| lists::remove(c, id))
}

// ---- reviews ----

#[tauri::command]
pub fn list_reviews(db: State<Db>) -> AppResult<Vec<ReviewView>> {
    db.with(|c| reviews::list(c))
}

#[tauri::command]
pub fn schedule_review(db: State<Db>, task_id: i64, due_day: String) -> AppResult<ReviewView> {
    db.with(|c| reviews::schedule(c, task_id, &due_day))
}

#[tauri::command]
pub fn reschedule_review(db: State<Db>, id: i64, due_day: String) -> AppResult<ReviewView> {
    db.with(|c| reviews::reschedule(c, id, &due_day))
}

#[tauri::command]
pub fn complete_review(db: State<Db>, id: i64, next_due: Option<String>) -> AppResult<()> {
    db.with(|c| reviews::complete(c, id, next_due.as_deref()))
}

#[tauri::command]
pub fn delete_review(db: State<Db>, id: i64) -> AppResult<()> {
    db.with(|c| reviews::remove(c, id))
}

// ---- settings & data ----

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    version: String,
    db_file: String,
    backup_dir: String,
}

#[tauri::command]
pub fn app_info(app: AppHandle, paths: State<AppPaths>) -> AppInfo {
    AppInfo {
        version: app.package_info().version.to_string(),
        db_file: paths.db_file.to_string_lossy().into_owned(),
        backup_dir: paths.backup_dir.to_string_lossy().into_owned(),
    }
}

#[tauri::command]
pub fn get_settings(db: State<Db>) -> AppResult<Settings> {
    db.with(|c| settings::get(c))
}

/// Saves settings; a shortcut that cannot be registered is rolled back.
#[tauri::command]
pub fn update_settings(
    app: AppHandle,
    db: State<Db>,
    wake: State<desktop::ReminderWake>,
    patch: SettingsPatch,
) -> AppResult<Settings> {
    let before = db.with(|c| settings::get(c))?;
    let shortcut_changed = patch
        .quick_shortcut
        .as_deref()
        .is_some_and(|s| s.trim() != before.quick_shortcut);
    let after = db.with(|c| settings::update(c, patch))?;
    wake.poke();
    if shortcut_changed && let Err(e) = desktop::register_shortcut(&app) {
        let restore = SettingsPatch {
            quick_shortcut: Some(before.quick_shortcut),
            ..Default::default()
        };
        db.with(|c| settings::update(c, restore))?;
        let _ = desktop::register_shortcut(&app);
        return Err(AppError::Invalid(e));
    }
    Ok(after)
}

#[tauri::command]
pub fn list_backups(paths: State<AppPaths>) -> AppResult<Vec<BackupInfo>> {
    backup::list(&paths.backup_dir)
}

#[tauri::command]
pub fn backup_now(db: State<Db>, paths: State<AppPaths>) -> AppResult<Vec<BackupInfo>> {
    db.with(|c| backup::snapshot(c, &paths.backup_dir, Some("manual")))?;
    backup::list(&paths.backup_dir)
}

/// Every record as CSV (UTF-8 with BOM, opens directly in Excel).
#[tauri::command]
pub fn export_csv(db: State<Db>, path: String) -> AppResult<()> {
    let text = db.with(|c| export::csv(c))?;
    std::fs::write(path, text)?;
    Ok(())
}

/// Records of a date range (or everything) as Markdown.
#[tauri::command]
pub fn export_markdown(
    db: State<Db>,
    path: String,
    from: Option<String>,
    to: Option<String>,
) -> AppResult<()> {
    let text = db.with(|c| export::markdown(c, from.as_deref(), to.as_deref()))?;
    std::fs::write(path, text)?;
    Ok(())
}

#[tauri::command]
pub fn export_data(db: State<Db>, path: String) -> AppResult<()> {
    let data = db.with(|c| transfer::export(c))?;
    let text = serde_json::to_string_pretty(&data).map_err(|e| AppError::Invalid(e.to_string()))?;
    std::fs::write(path, text)?;
    Ok(())
}

/// Replaces all data with an export file, after backing up the current data.
#[tauri::command]
pub fn import_data(
    app: AppHandle,
    db: State<Db>,
    paths: State<AppPaths>,
    wake: State<desktop::ReminderWake>,
    path: String,
) -> AppResult<ImportSummary> {
    let text = std::fs::read_to_string(path)?;
    let data: Value = serde_json::from_str(&text)
        .map_err(|e| AppError::Invalid(format!("file is not valid JSON: {e}")))?;
    let summary = db.with(|c| {
        backup::snapshot(c, &paths.backup_dir, Some("pre-import"))?;
        transfer::import(c, &data)
    })?;
    wake.poke();
    // Imported settings may carry another shortcut.
    if let Err(e) = desktop::register_shortcut(&app) {
        eprintln!("grindlog: {e}");
    }
    Ok(summary)
}

/// Read-only LLM status for the settings page; never includes the API key.
#[tauri::command]
pub fn llm_status(
    db: State<Db>,
    llm: State<std::sync::Arc<crate::llm::LlmClient>>,
) -> AppResult<crate::llm::LlmStatus> {
    db.with(|c| {
        let day = services::today(c)?;
        Ok(llm.config().status(crate::llm::calls_today(c, &day)?))
    })
}

// ---- galaxy ----

/// Star nodes of one dimension; `window_days` is 30, 90 or absent (all time).
#[tauri::command]
pub fn galaxy_nodes(
    db: State<Db>,
    dim: String,
    window_days: Option<i64>,
) -> AppResult<Vec<services::insights::StatRow>> {
    db.with(|c| services::galaxy::nodes(c, &dim, window_days))
}

#[tauri::command]
pub fn galaxy_detail(
    db: State<Db>,
    dim: String,
    key: String,
) -> AppResult<services::galaxy::GalaxyDetail> {
    db.with(|c| services::galaxy::detail(c, &dim, &key))
}

// ---- card study ----
#[tauri::command]
pub fn study_snapshot(db: State<Db>) -> AppResult<services::study::Snapshot> {
    db.with(|c| services::study::snapshot(c))
}

#[tauri::command]
pub fn study_import(db: State<Db>, text: String) -> AppResult<services::study::Pack> {
    db.with(|c| services::study::import_pack(c, &text))
}

#[tauri::command]
pub fn study_grade(
    db: State<Db>,
    id: String,
    rating: services::study::Rating,
    expected: Option<i64>,
) -> AppResult<services::study::Progress> {
    db.with(|c| services::study::grade(c, &id, rating, expected))
}

#[tauri::command]
pub fn study_export_pack(db: State<Db>, id: String, path: String) -> AppResult<()> {
    db.with(|c| {
        let data = services::study::read_sync(c, true, &id)?
            .ok_or(AppError::NotFound("knowledge pack"))?;
        let text =
            serde_json::to_string_pretty(&data).map_err(|e| AppError::Invalid(e.to_string()))?;
        std::fs::write(path, text)?;
        Ok(())
    })
}

/// Refuse installation if a consistent pre-update snapshot cannot be made.
#[tauri::command]
pub fn prepare_update(db: State<Db>, paths: State<AppPaths>) -> AppResult<()> {
    db.with(|c| {
        backup::snapshot(c, &paths.backup_dir, Some("pre-update"))?;
        crate::db::checkpoint(c)?;
        Ok(())
    })
}

#[tauri::command]
pub fn study_favorite(
    db: State<Db>,
    id: String,
    active: bool,
) -> AppResult<services::study::Favorite> {
    db.with(|c| services::study::set_favorite(c, &id, active))
}
