//! Thin Tauri command layer: lock the connection and delegate to services.

use std::sync::Mutex;

use rusqlite::Connection;
use tauri::State;

use crate::error::AppResult;
use crate::services::{
    self,
    catalog::{self, CatalogProblem},
    history::{self, DaySummary},
    lists::{self, ListItem, ListSummary, NewList},
    reviews::{self, ReviewView},
    tasks::{self, NewTask, Status, TaskEdit, TaskView},
};

pub struct Db(pub Mutex<Connection>);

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

#[tauri::command]
pub fn add_task(db: State<Db>, input: NewTask) -> AppResult<TaskView> {
    db.with(|c| tasks::add(c, input))
}

#[tauri::command]
pub fn update_task(db: State<Db>, id: i64, edit: TaskEdit) -> AppResult<TaskView> {
    db.with(|c| tasks::update(c, id, edit))
}

#[tauri::command]
pub fn set_task_status(db: State<Db>, id: i64, status: Status) -> AppResult<TaskView> {
    db.with(|c| tasks::set_status(c, id, status))
}

#[tauri::command]
pub fn delete_task(db: State<Db>, id: i64) -> AppResult<()> {
    db.with(|c| tasks::remove(c, id))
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
