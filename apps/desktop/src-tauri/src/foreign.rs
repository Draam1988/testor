//! Чужой файл `.test`: что проверяется до чтения. Файлы приходят от других людей, а библиотека
//! открывает всё, что лежит в папке, поэтому вредный или битый файл должен отклоняться сразу.

use crate::error::{AppError, AppResult};
use crate::test_file::{Asset, APPLICATION_ID};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use rusqlite::{limits::Limit, Connection, OpenFlags};
use std::path::Path;

/// С запасом: самый большой школьный тест — сотни вопросов и десятки картинок до 1 МБ.
const MAX_FILE: u64 = 200 << 20;
const MAX_ROWS: [(&str, u32); 4] = [("meta", 200), ("questions", 2_000), ("options", 40_000), ("assets", 4_000)];
const MAX_TEXT: u64 = 20 << 20;
const MAX_IMAGE: usize = 20 << 20;
/// Маленький файл может развернуться в гигабайты уже на телефоне.
const MAX_PIXELS: usize = 50_000_000;

pub fn not_test() -> AppError {
    AppError::new("Это не файл теста Тестора")
}

fn too_big() -> AppError {
    AppError::new("Файл теста слишком большой")
}

/// Сбой чтения чужого файла — его беда, а не программы.
pub fn broken(e: rusqlite::Error) -> AppError {
    eprintln!("файл теста не читается: {e}");
    AppError::new("Файл теста повреждён")
}

/// Открывает файл теста для чтения: это файл Тестора, в нём обычные таблицы, и размер в пределах.
pub fn open(path: &Path) -> AppResult<Connection> {
    let info = std::fs::metadata(path)?;
    if !info.is_file() {
        return Err(not_test());
    }
    if info.len() > MAX_FILE {
        return Err(too_big());
    }
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let app_id: i32 = conn.pragma_query_value(None, "application_id", |r| r.get(0)).map_err(|_| not_test())?;
    if app_id != APPLICATION_ID {
        return Err(not_test());
    }
    check(&conn).map_err(|e| e.unwrap_or_else(broken))?;
    Ok(conn)
}

/// Отказ с готовой фразой или сбой SQLite.
type Checked<T> = Result<T, Refused>;
enum Refused {
    Said(AppError),
    Sqlite(rusqlite::Error),
}
impl Refused {
    fn unwrap_or_else(self, f: impl FnOnce(rusqlite::Error) -> AppError) -> AppError {
        match self {
            Self::Said(e) => e,
            Self::Sqlite(e) => f(e),
        }
    }
}
impl From<rusqlite::Error> for Refused {
    fn from(e: rusqlite::Error) -> Self {
        Self::Sqlite(e)
    }
}

fn check(conn: &Connection) -> Checked<()> {
    conn.pragma_update(None, "trusted_schema", false)?;
    conn.set_limit(Limit::SQLITE_LIMIT_LENGTH, MAX_IMAGE as i32)?;
    for (table, max) in MAX_ROWS {
        // Под именем таблицы может стоять представление с бесконечным запросом, виртуальная таблица
        // или вычисляемое поле. Читаются только обычные.
        let plain: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM pragma_table_list WHERE schema = 'main' AND name = ?1 AND type = 'table')
                AND NOT EXISTS (SELECT 1 FROM pragma_table_xinfo(?1) WHERE hidden <> 0)",
            [table],
            |r| r.get(0),
        )?;
        if !plain {
            return Err(Refused::Said(not_test()));
        }
        // Счёт с пределом: в испорченном файле строки могут повторяться без конца.
        let rows: u32 = conn.query_row(&format!("SELECT COUNT(*) FROM (SELECT 1 FROM {table} NOT INDEXED LIMIT {})", max + 1), [], |r| r.get(0))?;
        if rows > max {
            return Err(Refused::Said(too_big()));
        }
    }
    // Размеры берутся из заголовков записей — содержимое ради этого не читается.
    let sum = |sql: &str| conn.query_row(sql, [], |r| r.get::<_, Option<i64>>(0)).map(|n| n.unwrap_or(0).max(0) as u64);
    let text = sum("SELECT SUM(octet_length(value)) FROM meta")?
        + sum("SELECT SUM(octet_length(text) + octet_length(data)) FROM questions")?
        + sum("SELECT SUM(octet_length(text)) FROM options")?;
    if text > MAX_TEXT || sum("SELECT SUM(octet_length(data)) FROM assets")? > MAX_FILE {
        return Err(Refused::Said(too_big()));
    }
    Ok(())
}

/// Вид картинки по содержимому — только те, что вставляет редактор.
fn image_mime(bytes: &[u8]) -> Option<&'static str> {
    match imagesize::image_type(bytes).ok()? {
        imagesize::ImageType::Png => Some("image/png"),
        imagesize::ImageType::Jpeg => Some("image/jpeg"),
        imagesize::ImageType::Gif => Some("image/gif"),
        imagesize::ImageType::Webp => Some("image/webp"),
        _ => None,
    }
}

const MIMES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];

/// С каким видом отдавать картинку: записанному верить нельзя, под ним может быть страница или скрипт.
pub fn served_mime(declared: &str, bytes: &[u8]) -> &'static str {
    image_mime(bytes).or_else(|| MIMES.into_iter().find(|m| *m == declared)).unwrap_or("application/octet-stream")
}

/// Картинка чужого файла: вид исправляется по содержимому, не картинка и слишком большая — отказ.
pub fn image(declared: &str, bytes: &[u8]) -> AppResult<Asset> {
    let mime = served_mime(declared, bytes);
    if !MIMES.contains(&mime) {
        return Err(AppError::new("В тесте вместо картинки другой файл"));
    }
    if bytes.len() > MAX_IMAGE || imagesize::blob_size(bytes).is_ok_and(|s| s.width.saturating_mul(s.height) > MAX_PIXELS) {
        return Err(AppError::new("В тесте слишком большая картинка"));
    }
    Ok(Asset { mime: mime.into(), data: B64.encode(bytes) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_file::{load, read_meta};
    use std::time::{Duration, Instant};

    const META: &str = "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);";
    const QUESTIONS: &str = "CREATE TABLE questions (id TEXT PRIMARY KEY, pos INTEGER, type TEXT, text TEXT, image_id TEXT, points REAL, data TEXT);";
    const OPTIONS: &str = "CREATE TABLE options (id TEXT PRIMARY KEY, question_id TEXT, pos INTEGER, text TEXT, image_id TEXT, correct INTEGER);";
    const ASSETS: &str = "CREATE TABLE assets (id TEXT PRIMARY KEY, mime TEXT NOT NULL, data BLOB NOT NULL);";

    /// Оба чтения — карточка в библиотеке и сам тест — отказывают, и быстро.
    fn refused(sql: &str) -> String {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("чужой.test");
        let conn = Connection::open(&path).unwrap();
        conn.pragma_update(None, "application_id", APPLICATION_ID).unwrap();
        conn.execute_batch(sql).unwrap();
        drop(conn);
        let started = Instant::now();
        let card = read_meta(&path).unwrap_err().0;
        assert_eq!(load(&path).unwrap_err().0, card);
        assert!(started.elapsed() < Duration::from_secs(3), "{:?}", started.elapsed());
        card
    }

    #[test]
    fn endless_view_instead_of_a_table() {
        let endless = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n) SELECT i AS key, i AS value FROM n";
        assert_eq!(refused(&format!("CREATE VIEW meta AS {endless}; {QUESTIONS}{OPTIONS}{ASSETS}")), not_test().0);
        let view = "CREATE VIEW questions AS WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n) SELECT i AS id FROM n;";
        assert_eq!(refused(&format!("{META}{view}{OPTIONS}{ASSETS}")), not_test().0);
        // Вычисляемое поле и отсутствующая таблица.
        let computed = "CREATE TABLE meta (key TEXT, value TEXT AS (hex(zeroblob(400000000))));";
        assert_eq!(refused(&format!("{computed}{QUESTIONS}{OPTIONS}{ASSETS}")), not_test().0);
        assert_eq!(refused(&format!("{META}{QUESTIONS}{OPTIONS}")), not_test().0);
    }

    #[test]
    fn too_many_rows_or_too_much_text() {
        let all = format!("{META}{QUESTIONS}{OPTIONS}{ASSETS}");
        let many = "INSERT INTO questions SELECT value, value, 'single', '', NULL, 1, '{}' FROM generate_series(1, 5000);";
        let many = many.replace("generate_series(1, 5000)", "(WITH RECURSIVE n(value) AS (SELECT 1 UNION ALL SELECT value + 1 FROM n LIMIT 5000) SELECT value FROM n)");
        assert_eq!(refused(&format!("{all}{many}")), too_big().0);
        let long = "INSERT INTO meta VALUES ('title', printf('%.*c', 15000000, 'x')), ('subject', printf('%.*c', 15000000, 'x'));";
        assert_eq!(refused(&format!("{all}{long}")), too_big().0);
    }

    #[test]
    fn only_pictures_pass_as_pictures() {
        let png = B64.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==").unwrap();
        // Вид исправляется по содержимому.
        assert_eq!(image("text/html", &png).unwrap().mime, "image/png");
        for (mime, bytes) in [("text/html", &b"<script>alert(1)</script>"[..]), ("image/svg+xml", b"<svg xmlns='http://www.w3.org/2000/svg'/>"), ("", b"")] {
            assert!(image(mime, bytes).is_err());
            assert_eq!(served_mime(mime, bytes), "application/octet-stream");
        }
        // Страница, названная картинкой, уйдёт как картинка — браузер её не выполнит (nosniff).
        assert_eq!(served_mime("image/png", b"<script>"), "image/png");
        let mut huge = png.clone();
        huge[16..24].copy_from_slice(&[0, 0, 0xc3, 0x50, 0, 0, 0xc3, 0x50]); // 50 000 × 50 000
        assert_eq!(image("image/png", &huge).unwrap_err().0, "В тесте слишком большая картинка");
    }

    /// Любой испорченный байт — отказ или прочитанный тест, но не зависание и не падение.
    #[test]
    fn damaged_files_never_hang() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.test");
        let doc: crate::test_file::TestDoc = serde_json::from_value(serde_json::json!({
            "title": "Т", "questions": (0..60).map(|i| serde_json::json!({ "id": format!("q{i}"), "type": "single", "text": "вопрос ".repeat(40),
                "points": 1, "options": [{ "id": format!("o{i}"), "text": "да", "correct": true }] })).collect::<Vec<_>>()
        }))
        .unwrap();
        crate::test_file::save(&path, &doc, 1).unwrap();
        let good = std::fs::read(&path).unwrap();
        let started = Instant::now();
        // Свой простой генератор: случайность повторяемая.
        let mut seed = 7u64;
        let mut next = |n: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        for _ in 0..300 {
            let mut bad = good.clone();
            for _ in 0..8 {
                // Чаще — в начале страниц: там указатели дерева.
                let at = if next(2) == 0 { next(bad.len() / 4096) * 4096 + next(120) } else { 100 + next(bad.len() - 100) };
                bad[at.max(100)] = next(256) as u8;
            }
            std::fs::write(&path, &bad).unwrap();
            let _ = read_meta(&path);
            let _ = load(&path);
        }
        assert!(started.elapsed() < Duration::from_secs(30), "{:?}", started.elapsed());
    }
}
