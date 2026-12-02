//! Thin Tauri command layer: lock the connection and delegate to services.

use std::sync::Mutex;

use rusqlite::Connection;
use tauri::State;

use crate::error::AppResult;
use crate::services::{
    self,
    tasks::{self, NewTask, Status, TaskEdit, TaskView},
};

pub struct Db(pub Mutex<Connection>);

impl Db {
    fn with<T>(&self, f: impl FnOnce(&mut Connection) -> AppResult<T>) -> AppResult<T> {
        let mut conn = self.0.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut conn)
    }
}

#[tauri::command]
pub fn today(db: State<Db>) -> AppResult<String> {
    db.with(|c| services::today(c))
}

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
