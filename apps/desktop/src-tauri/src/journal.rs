//! Журнал `journal.db` — один на программу: классы, ученики, (далее) уроки и результаты.
//!
//! Удаление «мягкое» (archived = 1): позже на учеников и классы будут ссылаться
//! результаты работ, и история не должна ломаться.

use crate::error::{AppError, AppResult};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::path::Path;
use std::sync::Mutex;

/// Миграции схемы по порядку. Индекс + 1 = версия (PRAGMA user_version).
const MIGRATIONS: &[&str] = &["
CREATE TABLE classes (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    archived INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE students (
    id TEXT PRIMARY KEY,
    class_id TEXT NOT NULL REFERENCES classes(id),
    name TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    archived INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX students_class ON students(class_id);
", "
CREATE TABLE lessons (
    id TEXT PRIMARY KEY,
    mode TEXT NOT NULL,
    class_id TEXT REFERENCES classes(id),
    started_at INTEGER NOT NULL,
    ended_at INTEGER
);
CREATE TABLE participants (
    id TEXT PRIMARY KEY,
    lesson_id TEXT NOT NULL REFERENCES lessons(id),
    student_id TEXT REFERENCES students(id),
    name TEXT NOT NULL,
    token TEXT NOT NULL UNIQUE,
    joined_at INTEGER NOT NULL,
    removed INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX participants_lesson ON participants(lesson_id);
", "
CREATE TABLE works (
    id TEXT PRIMARY KEY,
    lesson_id TEXT NOT NULL REFERENCES lessons(id),
    title TEXT NOT NULL,
    source_path TEXT,
    test_snapshot TEXT NOT NULL,
    settings TEXT NOT NULL,
    question_count INTEGER NOT NULL,
    max_score REAL NOT NULL,
    started_at INTEGER NOT NULL,
    deadline_at INTEGER,
    ended_at INTEGER
);
CREATE INDEX works_lesson ON works(lesson_id);
CREATE TABLE attempts (
    id TEXT PRIMARY KEY,
    work_id TEXT NOT NULL REFERENCES works(id),
    participant_id TEXT NOT NULL REFERENCES participants(id),
    status TEXT NOT NULL,
    started_at INTEGER NOT NULL,
    submitted_at INTEGER,
    score REAL,
    question_order TEXT NOT NULL,
    option_order TEXT NOT NULL,
    UNIQUE (work_id, participant_id)
);
CREATE TABLE answers (
    attempt_id TEXT NOT NULL REFERENCES attempts(id),
    question_id TEXT NOT NULL,
    option_ids TEXT NOT NULL,
    answered_at INTEGER NOT NULL,
    PRIMARY KEY (attempt_id, question_id)
);
", "
ALTER TABLE works ADD COLUMN results_released_at INTEGER;
", "
ALTER TABLE lessons ADD COLUMN join_code TEXT NOT NULL DEFAULT '';
", "
ALTER TABLE works ADD COLUMN assignees TEXT;
", "
ALTER TABLE works ADD COLUMN join_code TEXT NOT NULL DEFAULT '';
", "
ALTER TABLE answers ADD COLUMN manual_score REAL;
ALTER TABLE answers ADD COLUMN comment TEXT;
ALTER TABLE answers ADD COLUMN reviewed_at INTEGER;
", "
ALTER TABLE attempts ADD COLUMN variant TEXT;
", "
ALTER TABLE works ADD COLUMN qr_open INTEGER NOT NULL DEFAULT 0;
UPDATE works SET qr_open = 1 WHERE assignees IS NULL OR assignees = '[]';
CREATE TABLE matching_aliases (
    attempt_id TEXT NOT NULL REFERENCES attempts(id) ON DELETE CASCADE,
    question_id TEXT NOT NULL,
    canonical_id TEXT NOT NULL,
    public_id TEXT NOT NULL,
    PRIMARY KEY (attempt_id, question_id, canonical_id),
    UNIQUE (attempt_id, question_id, public_id)
);
", "
CREATE TABLE activity_events (
    attempt_id TEXT NOT NULL REFERENCES attempts(id) ON DELETE CASCADE,
    event_id TEXT NOT NULL,
    at INTEGER NOT NULL,
    hidden INTEGER NOT NULL,
    PRIMARY KEY (attempt_id, event_id)
);
CREATE INDEX activity_order ON activity_events(attempt_id, at, event_id);
", "
CREATE TABLE room_codes (
    id TEXT PRIMARY KEY,
    code TEXT NOT NULL UNIQUE,
    label TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    last_used_at INTEGER
);
", "
ALTER TABLE participants ADD COLUMN warnings INTEGER NOT NULL DEFAULT 0;
"];

pub struct Journal {
    conn: Mutex<Connection>,
    /// Разобранные копии тестов недавних работ: их читают на каждый ответ.
    pub(crate) work_doc_cache: Mutex<std::collections::HashMap<String, std::sync::Arc<crate::test_file::TestDoc>>>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Class {
    pub id: String,
    pub name: String,
    pub student_count: u32,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Student {
    pub id: String,
    pub class_id: String,
    pub name: String,
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AddStudentsResult {
    pub added: Vec<Student>,
    /// Имена, которые уже есть в классе, — не добавлены повторно.
    pub skipped: Vec<String>,
}

pub(crate) fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Пробелы схлопываются, края обрезаются.
pub(crate) fn clean_name(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Ключ сортировки по алфавиту: без учёта регистра, «ё» как «е».
pub(crate) fn sort_key(name: &str) -> String {
    name.to_lowercase().replace('ё', "е")
}

impl Journal {
    pub fn open(path: &Path) -> AppResult<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        Self::init(Connection::open(path)?)
    }

    #[cfg(any(test, feature = "devserver"))]
    pub fn in_memory() -> AppResult<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> AppResult<Self> {
        // WAL: каждая запись сразу на диске и не теряется при сбое программы.
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", true)?;
        migrate(&conn)?;
        Ok(Self { conn: Mutex::new(conn), work_doc_cache: Mutex::default() })
    }

    pub(crate) fn conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        // Если поток упал с захваченной блокировкой, соединение всё равно пригодно.
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    // ── Классы ──────────────────────────────────────────────────────────

    pub fn classes(&self) -> AppResult<Vec<Class>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT c.id, c.name,
                    (SELECT COUNT(*) FROM students s WHERE s.class_id = c.id AND s.archived = 0)
             FROM classes c WHERE c.archived = 0",
        )?;
        let mut list = stmt
            .query_map([], |r| {
                Ok(Class { id: r.get(0)?, name: r.get(1)?, student_count: r.get(2)? })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        // «5А» < «10Б»: сравниваем с учётом чисел в названии.
        list.sort_by(|a, b| natural_cmp(&sort_key(&a.name), &sort_key(&b.name)));
        Ok(list)
    }

    pub fn create_class(&self, name: &str, now: u64) -> AppResult<Class> {
        let name = clean_name(name);
        if name.is_empty() {
            return Err(AppError::new("Введите название класса"));
        }
        self.ensure_class_name_free(&name, None)?;
        let id = new_id();
        self.conn().execute(
            "INSERT INTO classes (id, name, created_at) VALUES (?1, ?2, ?3)",
            params![id, name, now as i64],
        )?;
        Ok(Class { id, name, student_count: 0 })
    }

    pub fn rename_class(&self, id: &str, name: &str) -> AppResult<()> {
        let name = clean_name(name);
        if name.is_empty() {
            return Err(AppError::new("Введите название класса"));
        }
        self.ensure_class_name_free(&name, Some(id))?;
        self.conn()
            .execute("UPDATE classes SET name = ?2 WHERE id = ?1", params![id, name])?;
        Ok(())
    }

    pub fn delete_class(&self, id: &str) -> AppResult<()> {
        self.conn()
            .execute("UPDATE classes SET archived = 1 WHERE id = ?1", params![id])?;
        Ok(())
    }

    fn ensure_class_name_free(&self, name: &str, except_id: Option<&str>) -> AppResult<()> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT id, name FROM classes WHERE archived = 0")?;
        let taken = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .any(|(id, n)| Some(id.as_str()) != except_id && sort_key(&n) == sort_key(name));
        if taken {
            return Err(AppError::new(format!("Класс «{name}» уже есть")));
        }
        Ok(())
    }

    // ── Ученики ─────────────────────────────────────────────────────────

    pub fn students(&self, class_id: &str) -> AppResult<Vec<Student>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT id, class_id, name FROM students WHERE class_id = ?1 AND archived = 0",
        )?;
        let mut list = stmt
            .query_map(params![class_id], |r| {
                Ok(Student { id: r.get(0)?, class_id: r.get(1)?, name: r.get(2)? })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        list.sort_by_key(|s| sort_key(&s.name));
        Ok(list)
    }

    /// Добавляет учеников списком. Пустые строки и уже существующие имена пропускаются.
    pub fn add_students(&self, class_id: &str, names: &[String], now: u64) -> AppResult<AddStudentsResult> {
        let mut conn = self.conn();
        let class_exists = conn
            .query_row(
                "SELECT 1 FROM classes WHERE id = ?1 AND archived = 0",
                params![class_id],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if !class_exists {
            return Err(AppError::new("Класс не найден"));
        }

        let mut existing: Vec<String> = conn
            .prepare("SELECT name FROM students WHERE class_id = ?1 AND archived = 0")?
            .query_map(params![class_id], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?
            .iter()
            .map(|n| sort_key(n))
            .collect();

        let tx = conn.transaction()?;
        let mut result = AddStudentsResult { added: Vec::new(), skipped: Vec::new() };
        {
            let mut insert = tx.prepare(
                "INSERT INTO students (id, class_id, name, created_at) VALUES (?1, ?2, ?3, ?4)",
            )?;
            for raw in names {
                let name = clean_name(raw);
                if name.is_empty() {
                    continue;
                }
                let key = sort_key(&name);
                if existing.contains(&key) {
                    result.skipped.push(name);
                    continue;
                }
                let id = new_id();
                insert.execute(params![id, class_id, name, now as i64])?;
                existing.push(key);
                result.added.push(Student { id, class_id: class_id.into(), name });
            }
        }
        tx.commit()?;
        Ok(result)
    }

    pub fn rename_student(&self, id: &str, name: &str) -> AppResult<()> {
        let name = clean_name(name);
        if name.is_empty() {
            return Err(AppError::new("Введите фамилию и имя"));
        }
        self.conn()
            .execute("UPDATE students SET name = ?2 WHERE id = ?1", params![id, name])?;
        Ok(())
    }

    pub fn delete_student(&self, id: &str) -> AppResult<()> {
        self.conn()
            .execute("UPDATE students SET archived = 1 WHERE id = ?1", params![id])?;
        Ok(())
    }
}

fn migrate(conn: &Connection) -> AppResult<()> {
    let version: usize = conn.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? as usize;
    if version > MIGRATIONS.len() {
        return Err(AppError::new(
            "Журнал создан более новой версией Тестора — обновите программу",
        ));
    }
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(version) {
        conn.execute_batch(&format!("BEGIN; {sql} PRAGMA user_version = {}; COMMIT;", i + 1))?;
    }
    Ok(())
}

/// Сравнение строк с учётом чисел: «5а» < «10а».
fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let lead_num = |s: &str| -> (Option<u64>, String) {
        let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
        (digits.parse().ok(), s[digits.len()..].to_string())
    };
    let (na, ra) = lead_num(a);
    let (nb, rb) = lead_num(b);
    match (na, nb) {
        (Some(x), Some(y)) => x.cmp(&y).then_with(|| ra.cmp(&rb)),
        _ => a.cmp(b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classes_sorted_naturally_and_names_unique() {
        let j = Journal::in_memory().unwrap();
        j.create_class("10Б", 1).unwrap();
        j.create_class("  5   А ", 1).unwrap();
        j.create_class("9А", 1).unwrap();
        let names: Vec<_> = j.classes().unwrap().into_iter().map(|c| c.name).collect();
        assert_eq!(names, ["5 А", "9А", "10Б"]);

        assert_eq!(j.create_class("9а", 1).unwrap_err().0, "Класс «9а» уже есть");
        assert!(j.create_class("   ", 1).is_err());
    }

    #[test]
    fn add_students_skips_duplicates_and_sorts_with_yo() {
        let j = Journal::in_memory().unwrap();
        let c = j.create_class("5А", 1).unwrap();
        let names = ["Петров Пётр", "", "Ёлкин Иван", "Ершов  Олег", "петров пётр", "Абрамова Анна"]
            .map(String::from);
        let r = j.add_students(&c.id, &names, 1).unwrap();
        assert_eq!(r.added.len(), 4);
        assert_eq!(r.skipped, ["петров пётр"]);

        let list: Vec<_> = j.students(&c.id).unwrap().into_iter().map(|s| s.name).collect();
        assert_eq!(list, ["Абрамова Анна", "Ёлкин Иван", "Ершов Олег", "Петров Пётр"]);
        assert_eq!(j.classes().unwrap()[0].student_count, 4);
    }

    #[test]
    fn soft_delete_hides_but_keeps_rows() {
        let j = Journal::in_memory().unwrap();
        let c = j.create_class("5А", 1).unwrap();
        let r = j.add_students(&c.id, &["Иванов Иван".into()], 1).unwrap();
        j.delete_student(&r.added[0].id).unwrap();
        assert!(j.students(&c.id).unwrap().is_empty());
        // Удалённого можно добавить заново как нового.
        assert_eq!(j.add_students(&c.id, &["Иванов Иван".into()], 2).unwrap().added.len(), 1);

        j.delete_class(&c.id).unwrap();
        assert!(j.classes().unwrap().is_empty());
        assert!(j.add_students(&c.id, &["X".into()], 3).is_err());
        // Имя удалённого класса снова свободно.
        assert!(j.create_class("5А", 4).is_ok());

        let rows: i64 = j.conn().query_row("SELECT COUNT(*) FROM students", [], |r| r.get(0)).unwrap();
        assert_eq!(rows, 2);
    }

    #[test]
    fn rename() {
        let j = Journal::in_memory().unwrap();
        let a = j.create_class("5А", 1).unwrap();
        j.create_class("5Б", 1).unwrap();
        assert!(j.rename_class(&a.id, "5б").is_err());
        j.rename_class(&a.id, "5 «А»").unwrap();
        let r = j.add_students(&a.id, &["Иванов".into()], 1).unwrap();
        j.rename_student(&r.added[0].id, " Иванов  Иван ").unwrap();
        assert_eq!(j.students(&a.id).unwrap()[0].name, "Иванов Иван");
    }

    #[test]
    fn upgrades_journal_from_first_version_keeping_classes() {
        // Журнал, созданный версией M2 (только классы и ученики).
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("journal.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(MIGRATIONS[0]).unwrap();
            conn.pragma_update(None, "user_version", 1).unwrap();
            conn.execute("INSERT INTO classes (id, name, created_at) VALUES ('c1', '5А', 1)", []).unwrap();
            conn.execute("INSERT INTO students (id, class_id, name, created_at) VALUES ('s1', 'c1', 'Иванов Иван', 1)", [])
                .unwrap();
        }
        let j = Journal::open(&path).unwrap();
        assert_eq!(j.classes().unwrap()[0].student_count, 1);
        let version: i64 = j.conn().pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert_eq!(version as usize, MIGRATIONS.len());
        // Новые таблицы работают.
        let lesson = j.start_lesson(crate::lessons::LessonMode::Named, Some("c1"), None, 2).unwrap();
        assert_eq!(lesson.class_name.as_deref(), Some("5А"));
    }

    #[test]
    fn answers_table_gets_review_columns() {
        let j = Journal::in_memory().unwrap();
        let n: i64 = j
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('answers') WHERE name IN ('manual_score', 'comment', 'reviewed_at')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 3);
    }

    #[test]
    fn reopen_keeps_data_and_does_not_rerun_migrations() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub").join("journal.db");
        let id = Journal::open(&path).unwrap().create_class("5А", 1).unwrap().id;
        let j = Journal::open(&path).unwrap();
        assert_eq!(j.classes().unwrap()[0].id, id);
    }
}
