//! Журнал `journal.db` — один на программу: классы, ученики, (далее) уроки и результаты.
//!
//! Удаление «мягкое» (archived = 1): позже на учеников и классы будут ссылаться
//! результаты работ, и история не должна ломаться.

use crate::error::{AppError, AppResult, ErrorKind};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::path::{Path, PathBuf};
use parking_lot::{ReentrantMutex, ReentrantMutexGuard};
use std::sync::Mutex;

/// Миграции схемы по порядку. Индекс + 1 = версия (PRAGMA user_version).
pub(crate) const MIGRATIONS: &[&str] = &["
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
", "
-- Ответы, пришедшие после конца работы. accepted: NULL — не решено, 1 — засчитано, 0 — нет.
CREATE TABLE late_answers (
    attempt_id TEXT NOT NULL REFERENCES attempts(id) ON DELETE CASCADE,
    question_id TEXT NOT NULL,
    option_ids TEXT NOT NULL,
    received_at INTEGER NOT NULL,
    after_report INTEGER NOT NULL,
    accepted INTEGER,
    PRIMARY KEY (attempt_id, question_id)
);
ALTER TABLE attempts ADD COLUMN report_seen_at INTEGER;
", "
-- Попытка, начатая заново: в итоги не входит.
ALTER TABLE attempts ADD COLUMN discarded INTEGER NOT NULL DEFAULT 0;
-- Сброс: когда; кто продолжил работу; под именем писал другой (продолжать нечего).
ALTER TABLE participants ADD COLUMN removed_at INTEGER;
ALTER TABLE participants ADD COLUMN continued_by TEXT;
ALTER TABLE participants ADD COLUMN started_over INTEGER NOT NULL DEFAULT 0;
", "
-- Итог автопроверки по вопросам на момент закрытия: {вопрос: {p: балл, parts: {часть: верна}}}.
-- NULL — попытка ещё идёт или закрыта старой версией.
ALTER TABLE attempts ADD COLUMN scored TEXT;
-- Ответ прислал телефон, с которого ученика сбросили.
ALTER TABLE late_answers ADD COLUMN old_phone INTEGER NOT NULL DEFAULT 0;
", "
-- Ответы прежнего и нынешнего телефонов на один вопрос хранятся рядом: решает учитель.
CREATE TABLE late_answers_new (
    attempt_id TEXT NOT NULL REFERENCES attempts(id) ON DELETE CASCADE,
    question_id TEXT NOT NULL,
    option_ids TEXT NOT NULL,
    received_at INTEGER NOT NULL,
    after_report INTEGER NOT NULL,
    accepted INTEGER,
    old_phone INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (attempt_id, question_id, old_phone)
);
INSERT INTO late_answers_new (attempt_id, question_id, option_ids, received_at, after_report, accepted, old_phone)
    SELECT attempt_id, question_id, option_ids, received_at, after_report, accepted, old_phone FROM late_answers;
DROP TABLE late_answers;
ALTER TABLE late_answers_new RENAME TO late_answers;
", "
-- Время события, каким его назвал телефон, если ему нельзя верить: в `at` тогда время получения.
ALTER TABLE activity_events ADD COLUMN reported_at INTEGER;
", "
-- Прежних телефонов бывает несколько: ответы лежат рядом по приславшей подписи.
CREATE TABLE late_answers_new (
    attempt_id TEXT NOT NULL REFERENCES attempts(id) ON DELETE CASCADE,
    question_id TEXT NOT NULL,
    sender_id TEXT NOT NULL,
    option_ids TEXT NOT NULL,
    received_at INTEGER NOT NULL,
    after_report INTEGER NOT NULL,
    accepted INTEGER,
    old_phone INTEGER NOT NULL,
    PRIMARY KEY (attempt_id, question_id, sender_id)
);
INSERT INTO late_answers_new (attempt_id, question_id, sender_id, option_ids, received_at, after_report, accepted, old_phone)
    SELECT l.attempt_id, l.question_id, CASE l.old_phone WHEN 1 THEN 'прежний' ELSE a.participant_id END,
           l.option_ids, l.received_at, l.after_report, l.accepted, l.old_phone
    FROM late_answers l JOIN attempts a ON a.id = l.attempt_id;
DROP TABLE late_answers;
ALTER TABLE late_answers_new RENAME TO late_answers;
", "
-- Загрузка страницы и её монотонный счётчик, вопрос на экране, время получения. NULL — прежняя версия страницы.
ALTER TABLE activity_events ADD COLUMN load_id TEXT;
ALTER TABLE activity_events ADD COLUMN mono INTEGER;
ALTER TABLE activity_events ADD COLUMN question_id TEXT;
ALTER TABLE activity_events ADD COLUMN received_at INTEGER;
", "
-- Обрывы связи во время работы: от последнего отзыва телефона. common — пропали почти все сразу.
CREATE TABLE connection_gaps (
    id INTEGER PRIMARY KEY,
    attempt_id TEXT NOT NULL REFERENCES attempts(id) ON DELETE CASCADE,
    started_at INTEGER NOT NULL,
    ended_at INTEGER NOT NULL,
    open INTEGER NOT NULL DEFAULT 0,
    common INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX connection_gaps_attempt ON connection_gaps(attempt_id, started_at);
", "
CREATE INDEX activity_events_load ON activity_events(attempt_id, load_id, mono);
", "
-- Косвенные признаки со страницы: в счёт уходов не входят.
CREATE TABLE phone_signals (
    attempt_id TEXT NOT NULL REFERENCES attempts(id) ON DELETE CASCADE,
    signal_id TEXT NOT NULL,
    kind TEXT NOT NULL,
    at INTEGER NOT NULL,
    ms INTEGER NOT NULL DEFAULT 0,
    question_id TEXT,
    PRIMARY KEY (attempt_id, signal_id)
);
", "
-- «Проснись!»: сколько напоминаний телефон показал (warnings — сколько отправлено).
ALTER TABLE participants ADD COLUMN warnings_shown INTEGER NOT NULL DEFAULT 0;
", "
-- Цепочка сбросов ищется на каждое обновление пульта.
CREATE INDEX participants_continued ON participants(continued_by);
", "
-- NULL — показ тогда не считали: ноль выглядел бы как «телефон ничего не показал».
ALTER TABLE participants DROP COLUMN warnings_shown;
ALTER TABLE participants ADD COLUMN warnings_shown INTEGER;
", "
-- Картинки работ: одинаковая хранится один раз, сколько бы раз тест ни запускали.
-- У работ, запущенных раньше, картинки остаются внутри test_snapshot.
CREATE TABLE images (
    hash BLOB PRIMARY KEY,
    mime TEXT NOT NULL,
    data TEXT NOT NULL
);
CREATE TABLE work_images (
    work_id TEXT NOT NULL REFERENCES works(id) ON DELETE CASCADE,
    image_id TEXT NOT NULL,
    hash BLOB NOT NULL REFERENCES images(hash),
    PRIMARY KEY (work_id, image_id)
);
CREATE INDEX work_images_hash ON work_images(hash);
CREATE TRIGGER images_unused AFTER DELETE ON work_images
WHEN NOT EXISTS (SELECT 1 FROM work_images WHERE hash = OLD.hash)
BEGIN
    DELETE FROM images WHERE hash = OLD.hash;
END;
", "
-- «Проснись!»: когда отправлено последнее. По нему устаревшее не показывается вернувшемуся телефону.
ALTER TABLE participants ADD COLUMN warned_at INTEGER;
"];

pub struct Journal {
    /// Повторно входимая блокировка: метод журнала может вызывать другие, уже держа соединение.
    conn: ReentrantMutex<Connection>,
    /// Разобранные копии тестов недавних работ: их читают на каждый ответ.
    pub(crate) work_doc_cache: Mutex<std::collections::HashMap<String, std::sync::Arc<crate::test_file::TestDoc>>>,
    /// Счётчик изменений базы, при котором всё, кроме удалённого нарочно, уже есть в копии (`backups.rs`).
    pub(crate) saved_changes: Mutex<Option<i64>>,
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
    crate::answer_check::visible_text(name).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Ключ сравнения и сортировки имён: без регистра и ё/е, тире и дефис равны. Латинские буквы, на вид
/// неотличимые от русских, считаются русскими, если в имени есть русская буква или других букв в нём
/// нет: иначе «Иванoв» или «Poca» стали бы вторым учеником.
pub(crate) fn sort_key(name: &str) -> String {
    let russian = |c: char| {
        Some(match c {
            'a' => 'а', 'c' => 'с', 'e' | 'ë' => 'е', 'o' => 'о', 'p' => 'р', 'x' => 'х', 'y' => 'у', 'k' => 'к', 'm' => 'м', 't' => 'т', 'h' => 'н', 'b' => 'в',
            _ => return None,
        })
    };
    let name = crate::answer_check::visible_text(name);
    let key = crate::answer_check::plain_punctuation(&name).to_lowercase().replace('ё', "е");
    let has_russian = key.chars().any(|c| ('а'..='я').contains(&c));
    if !has_russian && key.chars().any(|c| c.is_alphabetic() && russian(c).is_none()) {
        return key;
    }
    key.chars().map(|c| russian(c).unwrap_or(c)).collect()
}

impl Journal {
    pub fn open(path: &Path) -> AppResult<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        // Пустой файл на месте журнала — потерянный журнал, а не новый: молча начинать с нуля нельзя.
        if std::fs::metadata(path).is_ok_and(|m| m.len() == 0) {
            return Err(damaged("файл пуст"));
        }
        let conn = Connection::open(path)?;
        let version = schema_version(&conn)?;
        // Повреждение в середине файла открытию не мешает и всплыло бы посреди урока.
        let check: String = conn.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
        if check != "ok" {
            return Err(damaged(&check));
        }
        // Новый журнал копировать незачем; копия делается, только когда схема изменится.
        if !(1..MIGRATIONS.len()).contains(&version) {
            return Self::init(conn);
        }
        let copy = backup(&conn, path, &format!("до-обновления-v{version}"))?;
        // Второе соединение — чтобы после неудачи узнать, успело ли что-то измениться.
        let probe = Connection::open(path)?;
        match Self::init(conn) {
            Ok(journal) => {
                prune_backups(&backups_dir(path), "до-обновления", &copy);
                Ok(journal)
            }
            Err(e) => {
                // Журнал остался прежним — лишняя копия не нужна: иначе каждая попытка плодит новую.
                if e.1 != ErrorKind::Damaged && schema_version(&probe).is_ok_and(|v| v == version) {
                    let _ = std::fs::remove_file(&copy);
                }
                eprintln!("обновление журнала не удалось: {e}");
                Err(AppError("Не удалось обновить журнал для этой версии программы. Данные не потеряны.".into(), e.1))
            }
        }
    }

    #[cfg(any(test, feature = "devserver"))]
    pub fn in_memory() -> AppResult<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    pub(crate) fn init(conn: Connection) -> AppResult<Self> {
        // WAL: каждая запись сразу на диске и не теряется при сбое программы.
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", true)?;
        migrate(&conn)?;
        // Программа закрылась посреди обрыва: он кончился там, где его последний раз записали.
        conn.execute("UPDATE connection_gaps SET open = 0 WHERE open = 1", [])?;
        Ok(Self { conn: ReentrantMutex::new(conn), work_doc_cache: Mutex::default(), saved_changes: Mutex::default() })
    }

    pub(crate) fn conn(&self) -> ReentrantMutexGuard<'_, Connection> {
        self.conn.lock()
    }

    /// Составная операция целиком: проверка и запись в одной транзакции, другие потоки ждут.
    /// Всё, что зависит от состояния («имя свободно», «работа идёт»), читать заново внутри:
    /// переданные снаружи копии к этому моменту могли устареть. Вложенный вызов входит в ту же
    /// транзакцию; его ошибку надо вернуть наверх (`?`) — тогда отменится всё целиком.
    pub(crate) fn atomic<T>(&self, f: impl FnOnce() -> AppResult<T>) -> AppResult<T> {
        let conn = self.conn();
        if !conn.is_autocommit() {
            return f();
        }
        // При ошибке и при панике транзакция откатывается сама, когда `tx` уничтожается.
        let tx = rusqlite::Transaction::new_unchecked(&conn, rusqlite::TransactionBehavior::Immediate)?;
        let result = f()?;
        tx.commit()?;
        Ok(result)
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
        self.atomic(|| {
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
        })
    }

    pub fn rename_class(&self, id: &str, name: &str) -> AppResult<()> {
        self.atomic(|| {
            let name = clean_name(name);
            if name.is_empty() {
                return Err(AppError::new("Введите название класса"));
            }
            self.ensure_class_name_free(&name, Some(id))?;
            self.conn()
                .execute("UPDATE classes SET name = ?2 WHERE id = ?1", params![id, name])?;
            Ok(())
        })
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
        self.atomic(|| {
            let conn = self.conn();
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

            let mut result = AddStudentsResult { added: Vec::new(), skipped: Vec::new() };
            {
                let mut insert = conn.prepare(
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
            Ok(result)
        })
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

pub(crate) fn damaged(why: &str) -> AppError {
    AppError(format!("Файл журнала повреждён: {why}"), ErrorKind::Damaged)
}

/// Сколько копий одного вида хранить.
const KEEP_BACKUPS: usize = 5;

/// Папка копий рядом с журналом.
pub fn backups_dir(journal: &Path) -> PathBuf {
    journal.with_file_name("backups")
}

/// Согласованная копия журнала (вместе с тем, что ещё лежит в WAL): `backups/journal-<время>-<вид>.db`.
/// Сначала пишется во временный файл: недописанная копия не должна сойти за настоящую.
pub(crate) fn backup(conn: &Connection, journal: &Path, kind: &str) -> AppResult<PathBuf> {
    let failed = |e: String| AppError::internal(format!("Не удалось сделать копию журнала: {e}"));
    let dir = backups_dir(journal);
    std::fs::create_dir_all(&dir).map_err(|e| failed(e.to_string()))?;
    let stamp: String = conn.query_row("SELECT strftime('%Y-%m-%d_%H-%M-%S', 'now', 'localtime')", [], |r| r.get(0))?;
    // Две копии за секунду или часы перевели назад: прежнюю не затираем. Номер — следующий за последним,
    // а не первый свободный: освободившийся после чистки сделал бы новую копию старой.
    let last = crate::backups::last_number(&dir, &stamp, kind);
    let number = if last == 0 { String::new() } else { format!("-{}", last + 1) };
    let path = dir.join(format!("journal-{stamp}{number}-{kind}.db"));
    // Недописанные копии остаются, если программу закрыли посреди копирования.
    remove_unfinished(&dir);
    let tmp = path.with_extension("tmp");
    let copied = conn
        .execute("VACUUM INTO ?1", [tmp.to_string_lossy()])
        .map_err(AppError::from)
        .and_then(|_| Ok(std::fs::File::options().write(true).open(&tmp)?.sync_all()?))
        .and_then(|()| Ok(std::fs::rename(&tmp, &path)?));
    if let Err(e) = copied {
        let _ = std::fs::remove_file(&tmp);
        return Err(AppError(format!("Не удалось сделать копию журнала: {}", e.0), e.1));
    }
    Ok(path)
}

/// Недописанные копии и их черновики SQLite (`….tmp`, `….tmp-journal`).
pub(crate) fn remove_unfinished(dir: &Path) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if entry.path().extension().is_some_and(|x| x == "tmp" || x == "tmp-journal") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Оставляет последние копии этого вида. Имена начинаются со времени — порядок по имени верен,
/// но часы могли перевести назад, поэтому только что сделанная копия `fresh` не удаляется никогда.
pub(crate) fn prune_backups(dir: &Path, group: &str, fresh: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            p != fresh && name.starts_with("journal-") && name.ends_with(".db") && name.contains(group)
        })
        .collect();
    files.sort();
    for old in files.iter().rev().skip(KEEP_BACKUPS - 1) {
        let _ = std::fs::remove_file(old);
    }
}

/// Убирает повреждённый журнал в сторону (не удаляя), чтобы программа начала новый.
pub fn set_aside_damaged(journal: &Path) -> AppResult<PathBuf> {
    // Только если файл и правда не открывается: исправный журнал так потерять нельзя.
    match Journal::open(journal) {
        Err(AppError(_, ErrorKind::Damaged)) => {}
        Ok(_) => return Err(AppError::new("Журнал открывается — нажмите «Попробовать ещё раз»")),
        Err(e) => return Err(e),
    }
    let target = journal.with_file_name(format!("journal-повреждён-{}.db", crate::now_ms()));
    // Основной файл — первым: если он занят, ничего не сдвинулось.
    std::fs::rename(journal, &target)?;
    for suffix in ["-wal", "-shm"] {
        let mut from = journal.as_os_str().to_owned();
        from.push(suffix);
        let mut to = target.as_os_str().to_owned();
        to.push(suffix);
        if Path::new(&from).exists() {
            std::fs::rename(&from, &to)?;
        }
    }
    Ok(target)
}

/// Версия схемы. Заодно первое чтение файла: повреждённый заголовок обнаружится здесь.
pub(crate) fn schema_version(conn: &Connection) -> AppResult<usize> {
    let version = conn.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? as usize;
    if version > MIGRATIONS.len() {
        return Err(AppError(
            "Журнал создан более новой версией Тестора — обновите программу".into(),
            ErrorKind::Newer,
        ));
    }
    Ok(version)
}

pub(crate) fn migrate(conn: &Connection) -> AppResult<()> {
    let version = schema_version(conn)?;
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(version) {
        if let Err(e) = conn.execute_batch(&format!("BEGIN; {sql} PRAGMA user_version = {}; COMMIT;", i + 1)) {
            // Соединение после неудачи может работать дальше (восстановление из копии).
            if !conn.is_autocommit() {
                conn.execute_batch("ROLLBACK")?;
            }
            return Err(e.into());
        }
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

    fn backup_names(path: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(backups_dir(path))
            .map(|d| d.map(|e| e.unwrap().file_name().into_string().unwrap()).collect())
            .unwrap_or_default();
        names.sort();
        names
    }

    fn old_journal(path: &Path) {
        let conn = Connection::open(path).unwrap();
        conn.pragma_update(None, "journal_mode", "WAL").unwrap();
        conn.execute_batch(MIGRATIONS[0]).unwrap();
        conn.pragma_update(None, "user_version", 1).unwrap();
        conn.execute("INSERT INTO classes (id, name, created_at) VALUES ('c1', '5А', 1)", []).unwrap();
    }

    #[test]
    fn backup_is_made_before_migration_and_holds_old_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("journal.db");
        old_journal(&path);
        drop(Journal::open(&path).unwrap());
        let names = backup_names(&path);
        assert_eq!(names.len(), 1, "{names:?}");
        assert!(names[0].ends_with("-до-обновления-v1.db"), "{names:?}");
        let copy = Connection::open(backups_dir(&path).join(&names[0])).unwrap();
        assert_eq!(schema_version(&copy).unwrap(), 1);
        let class: String = copy.query_row("SELECT name FROM classes", [], |r| r.get(0)).unwrap();
        assert_eq!(class, "5А");
        // Схема не меняется — новых копий нет; у нового журнала копий нет вовсе.
        drop(Journal::open(&path).unwrap());
        assert_eq!(backup_names(&path).len(), 1);
        let fresh = dir.path().join("fresh").join("journal.db");
        drop(Journal::open(&fresh).unwrap());
        assert!(backup_names(&fresh).is_empty());
    }

    #[test]
    fn failed_backup_stops_migration() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("journal.db");
        old_journal(&path);
        // На месте папки копий — файл: копию сделать нельзя.
        std::fs::write(backups_dir(&path), "x").unwrap();
        let e = Journal::open(&path).err().unwrap();
        assert!(e.0.contains("копию журнала"), "{}", e.0);
        assert_eq!(schema_version(&Connection::open(&path).unwrap()).unwrap(), 1);
    }

    #[test]
    fn old_backups_are_pruned() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..8 {
            std::fs::write(dir.path().join(format!("journal-2026-01-0{i}_10-00-00-до-обновления-v{i}.db")), "").unwrap();
        }
        std::fs::write(dir.path().join("journal-2025-01-01_10-00-00-день.db"), "").unwrap();
        // Самая старая по имени — только что сделанная (часы перевели назад): её не трогаем.
        let fresh = dir.path().join("journal-2026-01-00_10-00-00-до-обновления-v0.db");
        prune_backups(dir.path(), "до-обновления", &fresh);
        assert!(fresh.exists());
        let left = std::fs::read_dir(dir.path()).unwrap().count();
        assert_eq!(left, KEEP_BACKUPS + 1);
        assert!(!dir.path().join("journal-2026-01-03_10-00-00-до-обновления-v3.db").exists());
        assert!(dir.path().join("journal-2026-01-04_10-00-00-до-обновления-v4.db").exists());
    }

    #[test]
    fn failed_migration_does_not_pile_up_backups() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("journal.db");
        old_journal(&path);
        // Таблица из будущей миграции уже есть — обновление упрётся в неё.
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch("CREATE TABLE lessons (id TEXT)").unwrap();
        drop(conn);
        std::fs::create_dir_all(backups_dir(&path)).unwrap();
        std::fs::write(backups_dir(&path).join("journal-2025-01-01_10-00-00-до-обновления-v1.db"), "").unwrap();
        std::fs::write(backups_dir(&path).join("journal-брошенная.tmp"), "").unwrap();
        for _ in 0..7 {
            let e = Journal::open(&path).err().unwrap();
            assert!(!e.0.contains("CREATE"), "{}", e.0);
        }
        assert_eq!(backup_names(&path), ["journal-2025-01-01_10-00-00-до-обновления-v1.db"]);
        assert_eq!(schema_version(&Connection::open(&path).unwrap()).unwrap(), 1);
    }

    #[test]
    fn damage_in_the_middle_and_empty_file_are_noticed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("journal.db");
        let j = Journal::open(&path).unwrap();
        let class = j.create_class("5А", 1).unwrap();
        let names: Vec<String> = (0..3000).map(|i| format!("Ученик Номер{i}")).collect();
        j.add_students(&class.id, &names, 1).unwrap();
        drop(j);
        let mut bytes = std::fs::read(&path).unwrap();
        let from = bytes.len() * 2 / 3;
        bytes[from..].fill(0x5a);
        std::fs::write(&path, &bytes).unwrap();
        assert_eq!(Journal::open(&path).err().unwrap().1, ErrorKind::Damaged);
        assert!(set_aside_damaged(&path).unwrap().exists());

        std::fs::write(&path, "").unwrap();
        assert_eq!(Journal::open(&path).err().unwrap().1, ErrorKind::Damaged);
    }

    #[test]
    fn damaged_journal_is_set_aside_with_its_wal() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("journal.db");
        std::fs::write(&path, "это не база данных ".repeat(200)).unwrap();
        let wal = dir.path().join("journal.db-wal");
        std::fs::write(&wal, "хвост").unwrap();
        let moved = set_aside_damaged(&path).unwrap();
        assert!(moved.exists());
        // Старый WAL не должен достаться новому журналу или положенной сюда копии.
        assert!(!wal.exists());
        drop(Journal::open(&path).unwrap());
    }

    #[test]
    fn damaged_and_newer_journals_are_told_apart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("journal.db");
        drop(Journal::open(&path).unwrap());
        // Исправный журнал в сторону не убирается.
        assert!(set_aside_damaged(&path).is_err());
        assert!(path.exists());

        Connection::open(&path).unwrap().pragma_update(None, "user_version", 999).unwrap();
        assert_eq!(Journal::open(&path).err().unwrap().1, ErrorKind::Newer);
        assert!(set_aside_damaged(&path).is_err());
        assert!(path.exists());

        let bad = dir.path().join("bad").join("journal.db");
        std::fs::create_dir_all(bad.parent().unwrap()).unwrap();
        std::fs::write(&bad, "это не база данных ".repeat(200)).unwrap();
        assert_eq!(Journal::open(&bad).err().unwrap().1, ErrorKind::Damaged);
        let moved = set_aside_damaged(&bad).unwrap();
        assert!(moved.exists() && !bad.exists());
        assert!(Journal::open(&bad).unwrap().classes().unwrap().is_empty());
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

    #[test]
    fn migrations_keep_scores_and_late_answers() {
        let conn = Connection::open_in_memory().unwrap();
        for sql in &MIGRATIONS[..15] {
            conn.execute_batch(sql).unwrap();
        }
        conn.execute_batch(
            "INSERT INTO lessons (id, mode, join_code, started_at) VALUES ('l', 'open', 'AAAAA', 1);
             INSERT INTO works (id, lesson_id, title, test_snapshot, settings, question_count, max_score, started_at)
                VALUES ('w', 'l', 'Т', '{}', '{}', 1, 1, 1);
             INSERT INTO participants (id, lesson_id, name, token, joined_at) VALUES ('p', 'l', 'Иванов', 't', 1);
             INSERT INTO attempts (id, work_id, participant_id, status, started_at, score, question_order, option_order)
                VALUES ('a', 'w', 'p', 'closed', 1, 2.5, '[]', '{}');
             INSERT INTO late_answers (attempt_id, question_id, option_ids, received_at, after_report, accepted)
                VALUES ('a', 'q', '[\"x\"]', 7, 1, 0);
             INSERT INTO activity_events (attempt_id, event_id, at, hidden) VALUES ('a', 'e', 5, 1);",
        )
        .unwrap();
        for sql in &MIGRATIONS[15..18] {
            conn.execute_batch(sql).unwrap();
        }
        // На версии 18 рядом лежал ответ прежнего телефона.
        conn.execute(
            "INSERT INTO late_answers (attempt_id, question_id, option_ids, received_at, after_report, old_phone) VALUES ('a', 'q', '[]', 8, 0, 1)",
            [],
        )
        .unwrap();
        for sql in &MIGRATIONS[18..] {
            conn.execute_batch(sql).unwrap();
        }
        let senders: Vec<String> = conn
            .prepare("SELECT sender_id FROM late_answers ORDER BY received_at")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(senders, ["p", "прежний"]);
        let event: (i64, bool, Option<i64>) =
            conn.query_row("SELECT at, hidden, reported_at FROM activity_events", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
        assert_eq!(event, (5, true, None));
        let details: (Option<String>, Option<i64>) = conn.query_row("SELECT load_id, received_at FROM activity_events", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(details, (None, None));
        let attempt: (f64, Option<String>) =
            conn.query_row("SELECT score, scored FROM attempts", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(attempt, (2.5, None));
        let late: (String, i64, bool, Option<bool>, bool) = conn
            .query_row("SELECT option_ids, received_at, after_report, accepted, old_phone FROM late_answers WHERE old_phone = 0", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .unwrap();
        assert_eq!(late, ("[\"x\"]".into(), 7, true, Some(false), false));
    }

    #[test]
    fn old_warnings_are_not_called_unseen_and_resets_are_found_by_index() {
        for from in [23, 24] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("journal.db");
            {
                let conn = Connection::open(&path).unwrap();
                for sql in &MIGRATIONS[..from] {
                    conn.execute_batch(sql).unwrap();
                }
                conn.execute_batch(
                    "INSERT INTO lessons (id, mode, join_code, started_at) VALUES ('l', 'open', 'AAAAA', 1);
                     INSERT INTO participants (id, lesson_id, name, token, joined_at, warnings) VALUES ('p', 'l', 'Иванов', 't', 1, 3);",
                )
                .unwrap();
                conn.pragma_update(None, "user_version", from as i64).unwrap();
            }
            let j = Journal::open(&path).unwrap();
            let p = j.participant("p").unwrap().unwrap();
            assert_eq!((p.warnings, p.warnings_shown), (3, None));
            assert!(!j.warning_shown("p").unwrap());
            let plan: String = j
                .conn()
                .query_row("EXPLAIN QUERY PLAN SELECT id FROM participants WHERE continued_by = 'p'", [], |r| r.get(3))
                .unwrap();
            assert!(plan.contains("participants_continued"), "{plan}");
        }
    }

    #[test]
    fn names_that_look_the_same_are_the_same() {
        assert_eq!(sort_key("Иванoв Петр"), sort_key("иванов Пётр"));
        assert_eq!(clean_name(" Ива\u{200B}нов  Андреи\u{306} "), "Иванов Андрей");
        assert_ne!(sort_key("Иванов"), sort_key("Иванова"));
        assert_eq!(sort_key("Poca"), sort_key("Роса"));
        assert_eq!(sort_key("Пëтр Иванов–Котов"), sort_key("Петр Иванов-Котов"));
        assert_eq!(sort_key("Иванов\u{FE0F}"), sort_key("Иванов"));
        assert_eq!(sort_key("Anna Cox"), "anna cox", "латинское имя не меняется");
    }

    #[test]
    fn migration_does_not_change_old_totals() {
        let conn = Connection::open_in_memory().unwrap();
        for sql in &MIGRATIONS[..14] {
            conn.execute_batch(sql).unwrap();
        }
        conn.execute_batch(
            "INSERT INTO lessons (id, mode, join_code, started_at) VALUES ('l', 'open', 'AAAAA', 1);
             INSERT INTO works (id, lesson_id, title, test_snapshot, settings, question_count, max_score, started_at)
                VALUES ('w', 'l', 'Т', '{}', '{}', 1, 1, 1);
             INSERT INTO participants (id, lesson_id, name, token, joined_at, removed) VALUES
                ('ivan1', 'l', 'Иванов', 't1', 1, 1), ('ivan2', 'l', 'Иванов', 't2', 2, 0);
             INSERT INTO attempts (id, work_id, participant_id, status, started_at, question_order, option_order) VALUES
                ('a1', 'w', 'ivan1', 'submitted', 1, '[]', '{}'), ('a2', 'w', 'ivan2', 'closed', 2, '[]', '{}');",
        )
        .unwrap();
        conn.execute_batch(MIGRATIONS[14]).unwrap();
        // Какая из двух попыток настоящая, программа не знает: обе остаются, как их видел учитель.
        let kept: i64 = conn.query_row("SELECT COUNT(*) FROM attempts WHERE discarded = 0", [], |r| r.get(0)).unwrap();
        assert_eq!(kept, 2);
    }

    #[test]
    fn images_are_stored_once_and_old_works_keep_theirs() {
        use crate::test_file::Asset;
        use crate::works::{tests::sample_doc, WorkSettings};
        let png = |data: &str| Asset { mime: "image/png".into(), data: data.into() };
        let mut doc = sample_doc();
        doc.assets.insert("a".into(), png(&"AAAA".repeat(250_000)));
        doc.assets.insert("b".into(), png("BBBB"));
        doc.questions[0].image_id = Some("a".into());
        doc.questions[1].image_id = Some("b".into());

        // Журнал прежней версии: картинки внутри копии теста.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("journal.db");
        {
            let conn = Connection::open(&path).unwrap();
            for sql in &MIGRATIONS[..26] {
                conn.execute_batch(sql).unwrap();
            }
            conn.pragma_update(None, "user_version", 26).unwrap();
            conn.execute("INSERT INTO lessons (id, mode, join_code, started_at, ended_at) VALUES ('l', 'open', 'AAAAA', 1, 3)", []).unwrap();
            conn.execute(
                "INSERT INTO works (id, lesson_id, title, test_snapshot, settings, question_count, max_score, started_at, ended_at, join_code)
                 VALUES ('old', 'l', 'Т', ?1, '{}', 2, 2, 1, 2, 'BBBBB')",
                [serde_json::to_string(&doc).unwrap()],
            )
            .unwrap();
        }
        let j = Journal::open(&path).unwrap();
        let count = |sql: &str| j.conn().query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!(j.work_image("old", "a").unwrap(), Some(doc.assets["a"].clone()));
        assert_eq!(j.work_doc("old").unwrap().questions, doc.questions);

        let size = || count("SELECT page_count * page_size FROM pragma_page_count, pragma_page_size");
        let before = size();
        let mut last = String::new();
        for n in 0..200u64 {
            let lesson = j.start_lesson(crate::lessons::LessonMode::Open, None, None, 10 + n).unwrap();
            last = j.start_work(&lesson.id, &doc, None, &WorkSettings::default(), None, 10 + n).unwrap().id;
            j.end_lesson(&lesson.id, 10 + n).unwrap();
        }
        assert_eq!(count("SELECT COUNT(*) FROM images"), 2);
        assert!(size() - before < 3_000_000, "журнал вырос на {}", size() - before);
        assert_eq!(j.work_image(&last, "a").unwrap(), Some(doc.assets["a"].clone()));
        assert_eq!(j.work_image(&last, "b").unwrap(), Some(doc.assets["b"].clone()));
        assert_eq!(j.work_image(&last, "нет").unwrap(), None);
        assert_eq!(j.work_image("нет такой работы", "a").unwrap(), None);

        // Картинка живёт, пока она нужна хоть одной работе.
        let ids: Vec<String> =
            j.conn().prepare("SELECT id FROM lessons WHERE id <> 'l'").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<Result<_, _>>().unwrap();
        for id in &ids[1..] {
            j.delete_lesson(id).unwrap();
        }
        assert_eq!(count("SELECT COUNT(*) FROM images"), 2);
        j.delete_lesson(&ids[0]).unwrap();
        assert_eq!(count("SELECT COUNT(*) FROM images") + count("SELECT COUNT(*) FROM work_images"), 0);
        assert!(j.work_image("old", "b").unwrap().is_some());
    }

    #[test]
    fn same_picture_under_two_ids_stays_one_for_the_pupil() {
        use crate::test_file::Asset;
        use crate::works::{tests::sample_doc, WorkSettings};
        let j = Journal::in_memory().unwrap();
        let mut doc = sample_doc();
        for id in ["a", "b"] {
            doc.assets.insert(id.into(), Asset { mime: "image/png".into(), data: "AAAA".into() });
        }
        doc.questions[0].image_id = Some("b".into());
        let lesson = j.start_lesson(crate::lessons::LessonMode::Open, None, None, 1).unwrap();
        let w = j.start_work(&lesson.id, &doc, None, &WorkSettings::default(), None, 1).unwrap();
        assert_eq!(j.work_doc(&w.id).unwrap().questions[0].image_id.as_deref(), Some("a"));
        assert!(j.work_image(&w.id, "a").unwrap().is_some());
    }
}
