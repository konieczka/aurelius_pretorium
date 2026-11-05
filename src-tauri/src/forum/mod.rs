//! The Forum: a local, GitHub-like page for a project's agents and their work. Thin commands over `store`; every change
//! is broadcast as `tasks-changed` so each window's page stays current without polling.
use rusqlite::Connection;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager};

use crate::{blocking, err, Res};

pub mod store;

/// The database, or why it couldn't be opened: that disables the Forum, not the app.
pub struct Forum(Mutex<Res<Connection>>);

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// Open the database and close the runs that the last quit cut off.
pub fn init(app: &AppHandle) -> Forum {
    let conn = app.path().app_data_dir().map_err(err).and_then(|dir| {
        std::fs::create_dir_all(&dir).map_err(err)?;
        let conn = store::open(&dir.join("forum.sqlite"))?;
        store::sweep(&conn, now_ms())?;
        Ok(conn)
    });
    if let Err(e) = &conn {
        eprintln!("forum: {e}");
    }
    Forum(Mutex::new(conn))
}

/// Run `f` on the database, off the main thread.
async fn with<T: Send + 'static>(app: AppHandle, f: impl FnOnce(&Connection) -> Res<T> + Send + 'static) -> Res<T> {
    blocking(move || {
        let forum = app.state::<Forum>();
        let conn = forum.0.lock().unwrap();
        f(conn.as_ref().map_err(|e| format!("The Forum's database couldn't be opened: {e}"))?)
    })
    .await
}

/// `with`, for a change: every window hears about it.
async fn change<T: Send + 'static>(app: AppHandle, f: impl FnOnce(&Connection) -> Res<T> + Send + 'static) -> Res<T> {
    let out = with(app.clone(), f).await?;
    let _ = app.emit("tasks-changed", ());
    Ok(out)
}

#[tauri::command]
pub async fn task_list(app: AppHandle, repo: String) -> Res<Vec<store::Task>> {
    with(app, move |c| store::task_list(c, &repo)).await
}

#[tauri::command]
pub async fn task_create(app: AppHandle, repo: String, title: String, body: String) -> Res<store::Task> {
    change(app, move |c| store::task_create(c, &repo, &title, &body, now_ms())).await
}

#[tauri::command]
pub async fn task_update(app: AppHandle, id: i64, title: String, body: String) -> Res<store::Task> {
    change(app, move |c| store::task_update(c, id, &title, &body, now_ms())).await
}

#[tauri::command]
pub async fn task_set_state(app: AppHandle, id: i64, state: String) -> Res<store::Task> {
    change(app, move |c| store::task_set_state(c, id, &state, now_ms())).await
}

#[tauri::command]
pub async fn repo_settings_get(app: AppHandle, repo: String) -> Res<store::RepoSettings> {
    with(app, move |c| store::settings_get(c, &repo)).await
}

#[tauri::command]
pub async fn repo_settings_set(app: AppHandle, repo: String, settings: store::RepoSettings) -> Res<()> {
    change(app, move |c| store::settings_set(c, &repo, &settings)).await
}
