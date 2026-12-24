//! Список недавно открытых тестов (хранится в папке настроек программы).

use crate::error::AppResult;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use tauri::{AppHandle, Manager};

const MAX_ITEMS: usize = 20;

/// Список читают и пишут из разных потоков: недописанный файл выглядел бы пустым.
static LOCK: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RecentTest {
    pub path: String,
    pub title: String,
    pub opened_at: u64,
    #[serde(default, skip_deserializing)]
    pub exists: bool,
}

fn file(app: &AppHandle) -> AppResult<PathBuf> {
    let dir = app.path().app_config_dir()?;
    std::fs::create_dir_all(&dir)?;
    Ok(dir.join("recent.json"))
}

fn read(app: &AppHandle) -> AppResult<Vec<RecentTest>> {
    let path = file(app)?;
    if !path.exists() {
        return Ok(Vec::new());
    }
    // Повреждённый список не должен мешать работе — начинаем с пустого.
    Ok(serde_json::from_slice(&std::fs::read(path)?).unwrap_or_default())
}

fn write(app: &AppHandle, items: &[RecentTest]) -> AppResult<()> {
    std::fs::write(file(app)?, serde_json::to_vec_pretty(items)?)?;
    Ok(())
}

pub fn list(app: &AppHandle) -> AppResult<Vec<RecentTest>> {
    let mut items = {
        let _one = lock();
        read(app)?
    };
    for item in &mut items {
        item.exists = PathBuf::from(&item.path).exists();
    }
    Ok(items)
}

pub fn touch(app: &AppHandle, path: &str, title: &str, now: u64) -> AppResult<()> {
    let _one = lock();
    let mut items = read(app)?;
    items.retain(|i| i.path != path);
    items.insert(
        0,
        RecentTest { path: path.into(), title: title.into(), opened_at: now, exists: true },
    );
    items.truncate(MAX_ITEMS);
    write(app, &items)
}

pub fn remove(app: &AppHandle, path: &str) -> AppResult<()> {
    let _one = lock();
    let mut items = read(app)?;
    items.retain(|i| i.path != path);
    write(app, &items)
}
