//! Ошибка, понятная пользователю: команды Tauri возвращают её текстом в интерфейс.

use serde::Serialize;

/// Что стоит за ошибкой: от этого зависит, повторять ли запрос и что предложить человеку.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ErrorKind {
    /// Отказ по правилам программы: фраза для учителя или ученика.
    Refusal,
    /// Приём закончился: работа сдана или закрыта, время вышло, подпись сброшена.
    /// Телефону надо перечитать состояние, а не исправлять ответ.
    Closed,
    /// Сбой программы, диска или базы: запрос можно повторить.
    Internal,
    /// Файл журнала повреждён или это не журнал.
    Damaged,
    /// Файл создан более новой версией программы.
    Newer,
}

#[derive(Debug)]
pub struct AppError(pub String, pub ErrorKind);

pub type AppResult<T> = Result<T, AppError>;

impl AppError {
    pub fn new(msg: impl Into<String>) -> Self {
        Self(msg.into(), ErrorKind::Refusal)
    }

    pub fn closed(msg: impl Into<String>) -> Self {
        Self(msg.into(), ErrorKind::Closed)
    }

    pub fn internal(msg: impl Into<String>) -> Self {
        Self(msg.into(), ErrorKind::Internal)
    }
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl Serialize for AppError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.0)
    }
}

/// Отдельная фраза: человек может исправить это сам.
pub const NO_SPACE: &str = "Не хватает места на диске компьютера. Освободите место и попробуйте ещё раз.";

impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        if e.kind() == std::io::ErrorKind::StorageFull {
            return Self::internal(NO_SPACE);
        }
        Self::internal(format!("Ошибка файла: {e}"))
    }
}

impl From<rusqlite::Error> for AppError {
    fn from(e: rusqlite::Error) -> Self {
        use rusqlite::ErrorCode::{DatabaseCorrupt, DiskFull, NotADatabase};
        let kind = match e.sqlite_error_code() {
            Some(DiskFull) => return Self::internal(NO_SPACE),
            Some(DatabaseCorrupt | NotADatabase) => ErrorKind::Damaged,
            _ => ErrorKind::Internal,
        };
        Self(format!("Ошибка базы данных: {e}"), kind)
    }
}

impl From<serde_json::Error> for AppError {
    fn from(e: serde_json::Error) -> Self {
        Self::internal(format!("Ошибка формата данных: {e}"))
    }
}

impl From<tauri::Error> for AppError {
    fn from(e: tauri::Error) -> Self {
        Self::internal(e.to_string())
    }
}

// Нужен, чтобы ошибку можно было вернуть из setup() через `?`.
impl std::error::Error for AppError {}
