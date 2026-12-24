//! Чужой файл `.test`: что проверяется до чтения. Файлы приходят от других людей, а библиотека
//! открывает всё, что лежит в папке, поэтому вредный или битый файл должен отклоняться сразу.

use crate::error::{AppError, AppResult};
use crate::test_file::{Asset, APPLICATION_ID, SCHEMA_VERSION};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use rusqlite::{limits::Limit, Connection, OpenFlags};
use std::path::Path;
use std::time::{Duration, Instant};

/// С запасом: самый большой школьный тест — сотни вопросов и десятки картинок до 1 МБ.
const MAX_FILE: u64 = 200 << 20;
const MAX_ROWS: [(&str, u32, &str); 4] = [
    ("meta", 200, "больше 200 полей"),
    ("questions", 2_000, "больше 2000 вопросов"),
    ("options", 40_000, "больше 40 000 ответов"),
    ("assets", 4_000, "больше 4000 картинок"),
];
const MAX_TEXT: u64 = 20 << 20;
/// Настройки в JSON при разборе занимают в памяти в сотню раз больше, чем в файле.
const MAX_META: u64 = 2 << 20;
const MAX_DATA: u64 = 4 << 20;
/// Дольше обычный тест не читается даже на слабом компьютере; карточка — быстрее всего теста.
const CARD_TIME: Duration = Duration::from_secs(3);
const LOAD_TIME: Duration = Duration::from_secs(30);
const MAX_IMAGE: usize = 20 << 20;
/// Маленький файл может развернуться в гигабайты уже на телефоне.
const MAX_PIXELS: usize = 50_000_000;

pub fn not_test() -> AppError {
    AppError::new("Это не файл теста Тестора")
}

fn too_big(what: &str) -> AppError {
    AppError::new(format!("Тест слишком большой: {what}"))
}

/// Не открылся: испорчен сам файл или до него сейчас не добраться. Второе — не повод его удалять.
pub fn broken(e: rusqlite::Error) -> AppError {
    use rusqlite::ErrorCode::{CannotOpen, DatabaseBusy, DatabaseLocked, OperationInterrupted, PermissionDenied, SystemIoFailure};
    eprintln!("файл теста не читается: {e}");
    match e.sqlite_error_code() {
        Some(DatabaseBusy | DatabaseLocked) => AppError::internal("Файл теста занят другой программой. Попробуйте ещё раз"),
        Some(CannotOpen | PermissionDenied | SystemIoFailure) => AppError::internal("Файл теста не читается. Проверьте, доступны ли диск и папка"),
        Some(OperationInterrupted) => AppError::new("Файл теста читается слишком долго — он повреждён"),
        _ => AppError::new("Файл теста повреждён"),
    }
}

/// Файл для карточки в библиотеке: их читается много подряд.
pub fn open_card(path: &Path) -> AppResult<Connection> {
    open(path, CARD_TIME)
}

pub fn open_test(path: &Path) -> AppResult<Connection> {
    open(path, LOAD_TIME)
}

/// Открывает файл теста для чтения: это файл Тестора, в нём обычные таблицы, и размер в пределах.
/// Индексы чужого файла никто не проверял, поэтому все запросы к нему — `NOT INDEXED`.
fn open(path: &Path, time: Duration) -> AppResult<Connection> {
    let info = std::fs::metadata(path)?;
    if !info.is_file() {
        return Err(not_test());
    }
    if info.len() > MAX_FILE {
        return Err(too_big("файл больше 200 МБ"));
    }
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI;
    let conn = Connection::open_with_flags(only_this_file(path)?, flags).map_err(broken)?;
    // Последний предохранитель — от испорченных указателей, которые проверки не предусмотрели.
    let started = Instant::now();
    conn.progress_handler(10_000, Some(move || started.elapsed() > time)).map_err(broken)?;
    let app_id: i32 = conn.pragma_query_value(None, "application_id", |r| r.get(0)).map_err(|e| match e.sqlite_error_code() {
        Some(rusqlite::ErrorCode::NotADatabase) => not_test(),
        _ => broken(e),
    })?;
    if app_id != APPLICATION_ID {
        return Err(not_test());
    }
    // Раньше остального: у новой версии могут быть другие таблицы и пределы.
    let version: i32 = conn.pragma_query_value(None, "user_version", |r| r.get(0)).map_err(broken)?;
    if version > SCHEMA_VERSION {
        return Err(AppError::new("Тест создан в более новой версии Тестора — обновите программу"));
    }
    check(&conn).map_err(|e| e.unwrap_or_else(broken))?;
    Ok(conn)
}

/// Адрес, по которому SQLite не трогает соседние файлы: подложенный рядом журнал изменений мог бы
/// подменить содержимое или повесить чтение. Тестор пишет файл целиком, журнала рядом не бывает.
fn only_this_file(path: &Path) -> AppResult<String> {
    let path = path.to_str().ok_or_else(|| AppError::new("Имя файла не читается"))?;
    let mut uri = String::from("file:");
    for b in path.bytes() {
        match b {
            b'/' | b'.' | b'-' | b'_' | b'0'..=b'9' | b'a'..=b'z' | b'A'..=b'Z' => uri.push(b as char),
            _ => uri.push_str(&format!("%{b:02X}")),
        }
    }
    Ok(uri + "?mode=ro&immutable=1")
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
    // Своего места в файле нет у представлений, триггеров и виртуальных таблиц.
    // Раньше остального: сведения о таблицах SQLite собирает, раскрывая все представления файла,
    // а их цепочка может раскрываться бесконечно.
    let views: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_schema WHERE type NOT IN ('table', 'index') OR rootpage = 0)",
        [],
        |r| r.get(0),
    )?;
    if views {
        return Err(Refused::Said(not_test()));
    }
    for (table, max, what) in MAX_ROWS {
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
            return Err(Refused::Said(too_big(what)));
        }
    }
    // Размеры берутся из заголовков записей — содержимое ради этого не читается. Считаются все
    // поля, и числовые тоже: в них может лежать текст, а много строк могут указывать на одну длинную запись.
    let sum = |table: &str, columns: &[&str]| {
        let row: Vec<_> = columns.iter().map(|c| format!("IFNULL(octet_length({c}), 0)")).collect();
        conn.query_row(&format!("SELECT SUM({}) FROM {table} NOT INDEXED", row.join(" + ")), [], |r| r.get::<_, Option<i64>>(0))
            .map(|n| n.unwrap_or(0).max(0) as u64)
    };
    let (meta, data) = (sum("meta", &["key", "value"])?, sum("questions", &["data"])?);
    let text = meta
        + data
        + sum("questions", &["id", "type", "text", "image_id", "pos", "points"])?
        + sum("options", &["id", "question_id", "text", "image_id", "pos", "correct"])?
        + sum("assets", &["id", "mime"])?;
    if text > MAX_TEXT {
        return Err(Refused::Said(too_big("тексты больше 20 МБ")));
    }
    if meta > MAX_META || data > MAX_DATA {
        return Err(Refused::Said(too_big("настройки теста больше 2 МБ или вопросов больше 4 МБ")));
    }
    if sum("assets", &["data"])? > MAX_FILE {
        return Err(Refused::Said(too_big("картинки больше 200 МБ")));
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

/// Самый большой кадр GIF: он бывает больше заявленного размера картинки.
fn gif_pixels(bytes: &[u8]) -> usize {
    let byte = |i: usize| bytes.get(i).copied().unwrap_or(0) as usize;
    let palette = |flags: usize| if flags & 0x80 != 0 { 3 << ((flags & 7) + 1) } else { 0 };
    let skip_blocks = |mut i: usize| {
        while byte(i) != 0 {
            i += byte(i) + 1;
        }
        i + 1
    };
    let mut largest = 0;
    let mut i = 13 + palette(byte(10));
    loop {
        match bytes.get(i) {
            Some(0x21) => i = skip_blocks(i + 2),
            Some(0x2c) => {
                let side = |at: usize| byte(i + at) | (byte(i + at + 1) << 8);
                largest = largest.max((side(1) + side(5)) * (side(3) + side(7)));
                i = skip_blocks(i + 11 + palette(byte(i + 9)));
            }
            _ => return largest,
        }
    }
}

/// Размер JPEG. `imagesize` не понимает заполняющих байтов `FF` перед меткой, а стандарт их допускает.
fn jpeg_pixels(bytes: &[u8]) -> Option<usize> {
    let two = |at: usize| Some((usize::from(*bytes.get(at)?) << 8) | usize::from(*bytes.get(at + 1)?));
    let mut i = 2;
    loop {
        if *bytes.get(i)? != 0xff {
            return None;
        }
        while *bytes.get(i)? == 0xff {
            i += 1;
        }
        match bytes[i] {
            0x01 | 0xd0..=0xd7 => i += 1,
            0xc4 | 0xc8 | 0xcc => i += 1 + two(i + 1)?,
            0xc0..=0xcf => return Some(two(i + 4)? * two(i + 6)?),
            _ => i += 1 + two(i + 1)?,
        }
    }
}

/// Картинка чужого файла: вид исправляется по содержимому, не картинка и слишком большая — отказ
/// (фраза продолжает «Вопрос 3: …»).
pub fn image(declared: &str, bytes: &[u8]) -> AppResult<Asset> {
    let mime = served_mime(declared, bytes);
    if !MIMES.contains(&mime) {
        return Err(AppError::new("вместо картинки другой файл"));
    }
    let too_big = || AppError::new("слишком большая картинка");
    if bytes.len() > MAX_IMAGE {
        return Err(too_big());
    }
    if image_mime(bytes).is_some() {
        let jpeg = if mime == "image/jpeg" { jpeg_pixels(bytes) } else { None };
        let pixels = jpeg
            .or_else(|| imagesize::blob_size(bytes).ok().map(|s| s.width.saturating_mul(s.height)))
            .ok_or_else(|| AppError::new("картинка повреждена"))?.max(if mime == "image/gif" { gif_pixels(bytes) } else { 0 });
        if pixels > MAX_PIXELS {
            return Err(too_big());
        }
    }
    Ok(Asset { mime: mime.into(), data: B64.encode(bytes) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_file::{load, read_meta};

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
        assert!(refused(&format!("{all}{many}")).contains("больше 2000 вопросов"));
        let long = "INSERT INTO meta VALUES ('title', printf('%.*c', 15000000, 'x')), ('subject', printf('%.*c', 15000000, 'x'));";
        assert!(refused(&format!("{all}{long}")).contains("тексты больше 20 МБ"));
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
        assert_eq!(image("image/png", &huge).unwrap_err().0, "слишком большая картинка");
    }

    /// Что программа не сможет открыть, она и не сохранит: прежний файл остаётся.
    #[test]
    fn unreadable_test_is_not_saved_over_the_old_one() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.test");
        let doc = |n: usize| -> crate::test_file::TestDoc {
            let questions: Vec<_> = (0..n).map(|i| serde_json::json!({ "id": format!("q{i}"), "type": "essay", "text": "?", "points": 1, "options": [] })).collect();
            serde_json::from_value(serde_json::json!({ "title": "Т", "questions": questions })).unwrap()
        };
        crate::test_file::save(&path, &doc(2_000), 1).unwrap();
        assert!(crate::test_file::save(&path, &doc(2_001), 2).unwrap_err().0.contains("больше 2000 вопросов"));
        assert_eq!(load(&path).unwrap().questions.len(), 2_000);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    /// Указатели индекса ведут по кругу на одну и ту же страницу: по нему в файле «миллиарды» строк.
    #[test]
    fn looped_index_is_not_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.test");
        let conn = Connection::open(&path).unwrap();
        conn.pragma_update(None, "application_id", APPLICATION_ID).unwrap();
        conn.execute_batch(&format!("{META}{QUESTIONS}{OPTIONS}{ASSETS} CREATE INDEX extra ON options(text);")).unwrap();
        for i in 0..1_500 {
            let id = format!("{i:0>200}");
            conn.execute("INSERT INTO questions VALUES (?1, ?2, 'essay', '?', NULL, 1, '{}')", rusqlite::params![id, i]).unwrap();
            conn.execute("INSERT INTO options VALUES (?1, ?1, ?2, ?1, NULL, 0)", rusqlite::params![id, i]).unwrap();
        }
        let page: usize = conn.pragma_query_value(None, "page_size", |r| r.get::<_, i64>(0)).unwrap() as usize;
        let roots: Vec<i64> = conn.prepare("SELECT rootpage FROM sqlite_schema WHERE type = 'index'").unwrap()
            .query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        drop(conn);
        let mut bytes = std::fs::read(&path).unwrap();
        let mut broken = 0;
        for root in roots {
            let at = (root as usize - 1) * page;
            if bytes[at] != 2 {
                continue; // индекс из одной страницы
            }
            let cells = u16::from_be_bytes([bytes[at + 3], bytes[at + 4]]) as usize;
            for i in 0..cells {
                let cell = at + u16::from_be_bytes([bytes[at + 12 + i * 2], bytes[at + 13 + i * 2]]) as usize;
                bytes[cell..cell + 4].copy_from_slice(&(root as u32).to_be_bytes());
            }
            broken += 1;
        }
        assert!(broken >= 2);
        std::fs::write(&path, bytes).unwrap();
        let started = Instant::now();
        assert_eq!(read_meta(&path).unwrap().question_count, 1_500);
        assert_eq!(load(&path).unwrap().questions.len(), 1_500);
        assert!(started.elapsed() < Duration::from_secs(3), "{:?}", started.elapsed());
    }

    #[test]
    fn long_ids_count_as_text_and_reading_time_is_limited() {
        let long = "INSERT INTO questions VALUES (printf('%.*c', 15000000, 'x'), 0, 'essay', '?', NULL, 1, '{}'), ('b', 1, printf('%.*c', 15000000, 'x'), '?', NULL, 1, '{}');";
        assert!(refused(&format!("{META}{QUESTIONS}{OPTIONS}{ASSETS}{long}")).contains("тексты больше 20 МБ"));

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.test");
        crate::test_file::save(&path, &serde_json::from_value(serde_json::json!({ "title": "Т", "questions": [] })).unwrap(), 1).unwrap();
        let conn = open(&path, Duration::from_millis(50)).unwrap();
        let endless = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n) SELECT COUNT(*) FROM n";
        let e = conn.query_row(endless, [], |r| r.get::<_, i64>(0)).unwrap_err();
        assert!(broken(e).0.contains("слишком долго"));
    }

    /// Представления с посторонними именами: каждое вдвое длиннее предыдущего.
    #[test]
    fn chain_of_views_is_refused() {
        let mut sql = format!("{META}{QUESTIONS}{OPTIONS}{ASSETS} CREATE VIEW v0 AS SELECT 1 AS a;");
        (1..18).for_each(|i| sql += &format!("CREATE VIEW v{i} AS SELECT x.a FROM v{0} x, v{0} y;", i - 1));
        assert_eq!(refused(&sql), not_test().0);
    }

    #[test]
    fn neighbours_of_the_file_are_not_read() {
        let dir = tempfile::tempdir().unwrap();
        // Знаки, которые в адресе значат другое.
        let path = dir.path().join(if cfg!(windows) { "тест 100% №1 #2.test" } else { "тест 100% №1 #2?.test" });
        let doc = serde_json::from_value(serde_json::json!({ "title": "Т", "questions": [] })).unwrap();
        crate::test_file::save(&path, &doc, 1).unwrap();
        for end in ["-journal", "-wal"] {
            let mut near = path.clone().into_os_string();
            near.push(end);
            std::fs::write(near, vec![0xd9; 4096]).unwrap();
        }
        assert_eq!(read_meta(&path).unwrap().title, "Т");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 3);
    }

    #[test]
    fn settings_have_their_own_limit() {
        let long = "INSERT INTO questions VALUES ('a', 0, 'essay', '?', NULL, 1, printf('%.*c', 9000000, ' '));";
        assert!(refused(&format!("{META}{QUESTIONS}{OPTIONS}{ASSETS}{long}")).contains("настройки"));
    }

    /// В числовом поле может лежать текст, и сортировка копировала бы его на диск.
    #[test]
    fn text_instead_of_numbers_is_counted() {
        let long = "INSERT INTO questions VALUES ('a', 0, 'essay', '?', NULL, 1, '{}');
            WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n LIMIT 25)
            INSERT INTO options SELECT i, 'a', printf('%.*c', 1000000, 'x'), '', NULL, 0 FROM n;";
        assert!(refused(&format!("{META}{QUESTIONS}{OPTIONS}{ASSETS}{long}")).contains("тексты"));
    }

    /// Весь путь: под видом картинки в файле лежит страница.
    #[test]
    fn test_with_a_page_instead_of_a_picture_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("т.test");
        let conn = Connection::open(&path).unwrap();
        conn.pragma_update(None, "application_id", APPLICATION_ID).unwrap();
        conn.execute_batch(&format!(
            "{META}{QUESTIONS}{OPTIONS}{ASSETS}
            INSERT INTO questions VALUES ('a', 0, 'essay', '?', 'p', 1, '{{}}');
            INSERT INTO assets VALUES ('p', 'text/html', CAST('<script>1</script>' AS BLOB));"
        ))
        .unwrap();
        drop(conn);
        assert_eq!(load(&path).unwrap_err().0, "Вопрос 1: вместо картинки другой файл");
    }

    #[test]
    fn jpeg_with_fill_bytes_is_accepted() {
        let jpeg = |side: u8| {
            let mut b = vec![0xff, 0xd8, 0xff, 0xff, 0xff, 0xe0, 0, 4, 0, 0, 0xff, 0xff, 0xc0, 0, 11, 8];
            b.extend([side, 0, side, 0, 1, 1, 0x11, 0]);
            b
        };
        assert_eq!(jpeg_pixels(&jpeg(1)), Some(65_536));
        assert!(image("image/jpeg", &jpeg(1)).is_ok());
        assert_eq!(image("image/jpeg", &jpeg(0x40)).unwrap_err().0, "слишком большая картинка");
    }

    #[test]
    fn frame_larger_than_the_gif_is_counted() {
        let mut gif = b"GIF89a\x01\0\x01\0\0\0\0\x21\xf9\x04\0\0\0\0\0\x2c\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0\x3b".to_vec();
        assert_eq!(gif_pixels(&gif), 1);
        assert!(image("image/gif", &gif).is_ok());
        gif[26..30].copy_from_slice(&[0x80, 0x3e, 0x80, 0x3e]); // 16 000 × 16 000
        assert_eq!(image("image/gif", &gif).unwrap_err().0, "слишком большая картинка");
    }

    #[test]
    fn cut_picture_is_refused() {
        assert_eq!(image("image/jpeg", b"\xff\xd8\xff\xe0\0\x10JFIF\0\x01\x01").unwrap_err().0, "картинка повреждена");
    }

    #[test]
    fn newer_version_asks_to_update() {
        let text = refused("PRAGMA user_version = 2; CREATE TABLE other (x);");
        assert!(text.contains("обновите программу"), "{text}");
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
