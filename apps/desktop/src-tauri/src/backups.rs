//! Копии журнала: ежедневные и восстановление из них. Копия перед миграцией делается в `journal.rs`.
use crate::error::{AppError, AppResult, ErrorKind};
use crate::journal::{backup, backups_dir, migrate, prune_backups, schema_version, set_aside_damaged, Journal};
use rusqlite::backup::{Backup, StepResult};
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

const DAY: &str = "день";
const BEFORE_RESTORE: &str = "перед-восстановлением";
/// Столько последних дней с копиями хранится; за день — одна, самая поздняя.
const KEEP_DAYS: usize = 7;
const CHECK_EVERY: Duration = Duration::from_secs(5 * 60);

/// Копирование и восстановление — по одному.
static BUSY: Mutex<()> = Mutex::new(());

fn busy() -> MutexGuard<'static, ()> {
    BUSY.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Copy {
    pub name: String,
    /// По часам компьютера: `2026-12-24T18:05:00`.
    pub made: String,
    pub before_update: bool,
    pub before_restore: bool,
    pub size: u64,
    pub classes: u32,
    pub lessons: u32,
}

/// Имя копии → время. Чужие файлы в папке копиями не считаются.
fn made(name: &str) -> Option<String> {
    let stamp = name.strip_prefix("journal-").filter(|n| n.ends_with(".db"))?.get(..19)?;
    let (date, time) = stamp.split_once('_')?;
    let digits = |s: &str| s.split('-').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
    (date.len() == 10 && digits(date) && digits(time)).then(|| format!("{date}T{}", time.replace('-', ":")))
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| made(n).is_some())
        .collect();
    names.sort();
    names
}

fn read_only(path: &Path) -> AppResult<Connection> {
    Ok(Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?)
}

/// Копии, которые открываются этой программой, новые сверху.
pub fn list(journal: &Path) -> Vec<Copy> {
    let dir = backups_dir(journal);
    let read = |name: String| -> AppResult<Copy> {
        let path = dir.join(&name);
        let conn = read_only(&path)?;
        if schema_version(&conn)? == 0 {
            return Err(AppError::new("не журнал"));
        }
        // В копии самой первой версии уроков ещё нет.
        let count = |sql: &str| conn.query_row(sql, [], |r| r.get(0)).unwrap_or(0);
        Ok(Copy {
            made: made(&name).unwrap_or_default(),
            before_update: name.contains("до-обновления"),
            before_restore: name.contains(BEFORE_RESTORE),
            size: std::fs::metadata(&path)?.len(),
            classes: count("SELECT COUNT(*) FROM classes WHERE archived = 0"),
            lessons: count("SELECT COUNT(*) FROM lessons"),
            name,
        })
    };
    names(&dir).into_iter().rev().filter_map(|n| read(n).ok()).collect()
}

/// Открывает копию для восстановления: целая и не новее программы.
fn open_copy(journal: &Path, name: &str) -> AppResult<Connection> {
    // Имя приходит из окна: только из списка папки, без путей.
    if !names(&backups_dir(journal)).iter().any(|n| n == name) {
        return Err(AppError::new("Такой копии нет"));
    }
    let conn = read_only(&backups_dir(journal).join(name))?;
    let check: String = conn.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
    if schema_version(&conn)? == 0 || check != "ok" {
        return Err(AppError::new("Эта копия повреждена — выберите другую"));
    }
    Ok(conn)
}

/// Заменяет содержимое журнала содержимым копии одной транзакцией: при сбое остаётся прежнее.
fn pour(from: &Connection, journal: &Path) -> AppResult<()> {
    let mut to = Connection::open(journal)?;
    to.busy_timeout(Duration::from_secs(10))?;
    let result = Backup::new(from, &mut to)?.step(-1)?;
    if result != StepResult::Done {
        return Err(AppError::internal("Журнал занят другой программой. Закройте её и попробуйте ещё раз."));
    }
    Ok(())
}

/// Журнал не открывается: повреждённый файл — в сторону, на его место — копия.
pub fn restore_damaged(journal: &Path, name: &str) -> AppResult<()> {
    let _busy = busy();
    let copy = open_copy(journal, name)?;
    // Откладывать уже нечего, если прошлая попытка оборвалась после переноса файла.
    if journal.exists() {
        set_aside_damaged(journal)?;
    }
    pour(&copy, journal)
}

fn prune_days(dir: &Path, fresh: &Path) {
    let mut days = HashSet::new();
    for name in names(dir).into_iter().rev().filter(|n| n.ends_with(&format!("-{DAY}.db"))) {
        let path = dir.join(&name);
        let day = made(&name).unwrap_or_default().chars().take(10).collect::<String>();
        // Часы могли перевести назад: только что сделанная копия не удаляется никогда.
        let keep = days.len() < KEEP_DAYS && days.insert(day);
        if !keep && path != fresh {
            let _ = std::fs::remove_file(path);
        }
    }
}

impl Journal {
    fn path(&self) -> AppResult<PathBuf> {
        self.conn().path().filter(|p| !p.is_empty()).map(PathBuf::from).ok_or_else(|| AppError::internal("Журнал не в файле"))
    }

    /// Копия за сегодня, если её нет или после неё закончился урок. Идёт урок — копия подождёт.
    pub fn daily_backup(&self) -> AppResult<Option<PathBuf>> {
        let _busy = busy();
        if self.active_lesson()?.is_some() {
            return Ok(None);
        }
        let path = self.path()?;
        // Своё соединение: большой журнал копируется долго, а программа тем временем работает.
        let conn = read_only(&path)?;
        let (empty, ended, today): (bool, i64, String) = conn.query_row(
            "SELECT NOT EXISTS (SELECT 1 FROM classes) AND NOT EXISTS (SELECT 1 FROM lessons),
                    (SELECT COALESCE(MAX(ended_at), 0) FROM lessons), strftime('%Y-%m-%d', 'now', 'localtime')",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let dir = backups_dir(&path);
        let covers = |name: &String| {
            let saved = std::fs::metadata(dir.join(name)).and_then(|m| m.modified()).ok();
            let saved = saved.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64);
            name.starts_with(&format!("journal-{today}")) && name.ends_with(&format!("-{DAY}.db")) && saved >= ended
        };
        if empty || names(&dir).iter().any(covers) {
            return Ok(None);
        }
        let copy = backup(&conn, &path, DAY)?;
        prune_days(&dir, &copy);
        Ok(Some(copy))
    }

    /// Возвращает журнал к копии. Нынешнее состояние перед этим тоже копируется.
    pub fn restore(&self, name: &str, now: u64) -> AppResult<()> {
        let _busy = busy();
        // Соединение не отпускаем: между копией и заменой никто не должен записать.
        let conn = self.conn();
        if self.active_lesson()?.is_some() {
            return Err(AppError::new("Идёт урок — сначала завершите его"));
        }
        let path = self.path()?;
        let copy = open_copy(&path, name)?;
        let before = backup(&conn, &path, BEFORE_RESTORE)?;
        let replaced = pour(&copy, &path).and_then(|()| migrate(&conn));
        self.work_doc_cache.lock().unwrap_or_else(|e| e.into_inner()).clear();
        if let Err(e) = replaced {
            pour(&read_only(&before)?, &path)?;
            eprintln!("восстановление не удалось: {e}");
            return Err(AppError("Не удалось восстановить журнал из этой копии. Журнал остался прежним.".into(), ErrorKind::Internal));
        }
        prune_backups(&backups_dir(&path), BEFORE_RESTORE, &before);
        // Урок, шедший в момент копии, давно кончился.
        conn.execute("UPDATE connection_gaps SET open = 0 WHERE open = 1", [])?;
        self.end_stale_lessons(now.saturating_add(1), 0)
    }
}

pub fn watch(journal: Arc<Journal>) {
    std::thread::spawn(move || loop {
        if let Err(e) = journal.daily_backup() {
            eprintln!("копия журнала не сделана: {e}");
        }
        std::thread::sleep(CHECK_EVERY);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lessons::LessonMode;

    fn journal() -> (tempfile::TempDir, PathBuf, Journal) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("journal.db");
        let j = Journal::open(&path).unwrap();
        (dir, path, j)
    }
    fn classes(j: &Journal) -> Vec<String> {
        j.classes().unwrap().into_iter().map(|c| c.name).collect()
    }

    #[test]
    fn one_copy_a_day_and_one_more_after_a_lesson() {
        let (_dir, path, j) = journal();
        assert_eq!(j.daily_backup().unwrap(), None, "пустой журнал копировать незачем");
        j.create_class("5А", 1).unwrap();
        assert!(j.daily_backup().unwrap().is_some());
        assert_eq!(j.daily_backup().unwrap(), None);
        let l = j.start_lesson(LessonMode::Open, None, None, crate::now_ms()).unwrap();
        assert_eq!(j.daily_backup().unwrap(), None);
        // Файловая система может хранить время с точностью до секунды.
        j.end_lesson(&l.id, crate::now_ms() + 2000).unwrap();
        std::thread::sleep(Duration::from_millis(1100));
        assert!(j.daily_backup().unwrap().is_some());
        // За день остаётся одна, последняя.
        let list = list(&path);
        assert_eq!((list.len(), list[0].classes, list[0].lessons), (1, 1, 1));
    }

    #[test]
    fn a_week_of_days_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let file = |d: u32, h: u32, kind: &str| dir.path().join(format!("journal-2026-01-{d:02}_{h:02}-00-00-{kind}.db"));
        for d in 1..=10 {
            std::fs::write(file(d, 8, DAY), "").unwrap();
            std::fs::write(file(d, 15, DAY), "").unwrap();
        }
        std::fs::write(file(1, 1, "до-обновления-v3"), "").unwrap();
        std::fs::write(dir.path().join("заметки.txt"), "").unwrap();
        prune_days(dir.path(), &file(1, 8, DAY));
        let left = names(dir.path());
        assert_eq!(left.len(), KEEP_DAYS + 2, "{left:?}");
        assert!(file(1, 8, DAY).exists() && !file(3, 15, DAY).exists() && !file(10, 8, DAY).exists() && file(4, 15, DAY).exists());
        assert!(dir.path().join("заметки.txt").exists());
    }

    #[test]
    fn restore_returns_the_copy_and_can_be_undone() {
        let (_dir, path, j) = journal();
        let c = j.create_class("5А", 1).unwrap();
        // Копия сделана посреди урока: после восстановления он не должен идти.
        let l = j.start_lesson(LessonMode::Open, None, None, 1000).unwrap();
        backup(&j.conn(), &path, DAY).unwrap();
        j.end_lesson(&l.id, 2000).unwrap();
        j.delete_class(&c.id).unwrap();
        j.create_class("6Б", 1).unwrap();
        let name = list(&path)[0].name.clone();
        j.restore(&name, 3000).unwrap();
        assert_eq!(classes(&j), ["5А"]);
        assert!(j.active_lesson().unwrap().is_none());
        // Прежнее состояние — в списке копий.
        let undo = list(&path).into_iter().find(|c| c.before_restore).unwrap();
        j.restore(&undo.name, 3000).unwrap();
        assert_eq!(classes(&j), ["6Б"]);
        // Запись после восстановления остаётся на диске.
        j.create_class("7В", 1).unwrap();
        drop(j);
        assert_eq!(classes(&Journal::open(&path).unwrap()), ["6Б", "7В"]);
    }

    #[test]
    fn bad_copies_and_running_lesson_are_refused() {
        let (_dir, path, j) = journal();
        j.create_class("5А", 1).unwrap();
        let good = j.daily_backup().unwrap().unwrap();
        let good = good.file_name().unwrap().to_str().unwrap();
        let broken = "journal-2026-01-01_10-00-00-день.db";
        std::fs::write(backups_dir(&path).join(broken), "не журнал ".repeat(500)).unwrap();
        assert_eq!(list(&path).len(), 1);
        for name in [broken, "../journal.db", "journal-2026-01-02_10-00-00-день.db"] {
            assert!(j.restore(name, 1).is_err(), "{name}");
        }
        j.start_lesson(LessonMode::Open, None, None, 1).unwrap();
        assert!(j.restore(good, 1).unwrap_err().0.contains("Идёт урок"));
        assert_eq!(classes(&j), ["5А"]);
    }

    #[test]
    fn copy_of_an_older_version_is_upgraded_or_rolled_back() {
        let (_dir, path, j) = journal();
        j.create_class("5А", 1).unwrap();
        std::fs::create_dir_all(backups_dir(&path)).unwrap();
        let old = |name: &str, extra: &str| {
            let conn = Connection::open(backups_dir(&path).join(name)).unwrap();
            conn.execute_batch(crate::journal::MIGRATIONS[0]).unwrap();
            conn.execute_batch(&format!("INSERT INTO classes (id, name, created_at) VALUES ('c', '1Я', 1); {extra} PRAGMA user_version = 1;")).unwrap();
        };
        // Таблица из будущей миграции уже есть — обновление упрётся в неё.
        old("journal-2026-01-01_10-00-00-до-обновления-v1.db", "CREATE TABLE lessons (id TEXT);");
        old("journal-2026-01-02_10-00-00-до-обновления-v1.db", "");
        assert!(j.restore("journal-2026-01-01_10-00-00-до-обновления-v1.db", 1).is_err());
        assert_eq!(classes(&j), ["5А"]);
        j.restore("journal-2026-01-02_10-00-00-до-обновления-v1.db", 1).unwrap();
        assert_eq!(classes(&j), ["1Я"]);
        j.start_lesson(LessonMode::Open, None, None, 1).unwrap();
    }

    #[test]
    fn damaged_journal_is_replaced_by_the_copy() {
        let (_dir, path, j) = journal();
        j.create_class("5А", 1).unwrap();
        let copy = j.daily_backup().unwrap().unwrap();
        let copy = copy.file_name().unwrap().to_str().unwrap().to_string();
        // Исправный журнал этим путём не заменить.
        assert!(restore_damaged(&path, &copy).is_err());
        drop(j);
        std::fs::write(&path, "это не база данных ".repeat(200)).unwrap();
        assert!(Journal::open(&path).is_err());
        restore_damaged(&path, &copy).unwrap();
        assert_eq!(classes(&Journal::open(&path).unwrap()), ["5А"]);
        assert!(std::fs::read_dir(path.parent().unwrap()).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().contains("повреждён")));
    }
}
