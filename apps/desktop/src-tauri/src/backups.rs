//! Копии журнала: ежедневные и восстановление из них. Копия перед миграцией делается в `journal.rs`.
use crate::error::{AppError, AppResult, ErrorKind, NO_SPACE};
use crate::journal::{backup, backups_dir, damaged, migrate, remove_unfinished, schema_version, set_aside_damaged, Journal};
use icu_normalizer::ComposingNormalizerBorrowed;
use rusqlite::backup::{Backup, StepResult};
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

const DAY: &str = "день";
const BEFORE_RESTORE: &str = "перед-восстановлением";
const BEFORE_DELETE: &str = "перед-удалением";
const OLD_JOURNAL: &str = "прежний-журнал";
/// Столько последних дней с копиями хранится; за день — одна, самая поздняя.
const KEEP_DAYS: usize = 7;
/// Копии перед удалением и восстановлением: последние и первая за каждый из недавних дней.
/// Первая — состояние до всей серии действий, самое ценное.
const KEEP_LAST: usize = 5;
const KEEP_FIRST_DAYS: usize = 3;
/// Столько копий остаётся у журналов, заменённых раньше последнего.
const KEEP_OLDER_JOURNAL: usize = 2;
const CHECK_EVERY: Duration = Duration::from_secs(5 * 60);

/// Копирование и восстановление — по одному.
static BUSY: Mutex<()> = Mutex::new(());
static FAILURE: Mutex<Option<String>> = Mutex::new(None);

fn busy() -> MutexGuard<'static, ()> {
    BUSY.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Serialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum CopyKind {
    Daily,
    BeforeUpdate,
    BeforeRestore,
    BeforeDelete,
    /// Копии журнала, который потом повредился и был заменён.
    OldJournal,
}

#[derive(Serialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Copies {
    /// Новые сверху.
    pub list: Vec<JournalCopy>,
    /// Сколько файлов не открылось: повреждены или созданы более новой программой.
    pub unreadable: u32,
    /// Почему не удалась последняя ежедневная копия.
    pub failure: Option<String>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct JournalCopy {
    pub name: String,
    /// По часам компьютера: `2026-12-24T18:05:00`.
    pub made: String,
    pub kind: CopyKind,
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

/// На старых дисках Mac (HFS+) система отдаёт «й» и «ё» двумя знаками — имена сравниваются собранными.
fn file_name(entry: &std::fs::DirEntry) -> Option<String> {
    Some(ComposingNormalizerBorrowed::new_nfc().normalize(entry.file_name().to_str()?).into_owned())
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| file_name(&e.ok()?))
        .filter(|n| made(n).is_some())
        .collect();
    names.sort_by_cached_key(|n| (made(n), number(n), n.clone()));
    names
}

/// Копии одной секунды различаются номером: первая — без него, вторая — `-2-`.
fn number(name: &str) -> u32 {
    name.get(28..).and_then(|rest| rest.split('-').next()?.parse().ok()).unwrap_or(1)
}

/// Наибольший номер копии этого вида за эту секунду; 0 — таких нет.
pub(crate) fn last_number(dir: &Path, stamp: &str, kind: &str) -> u32 {
    let same = |n: &&String| n.starts_with(&format!("journal-{stamp}-")) && n.ends_with(&format!("-{kind}.db"));
    names(dir).iter().filter(same).map(|n| number(n)).max().unwrap_or(0)
}

fn read_only(path: &Path) -> AppResult<Connection> {
    Ok(Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?)
}

pub fn list(journal: &Path) -> Copies {
    let dir = backups_dir(journal);
    let read = |name: String| -> AppResult<JournalCopy> {
        let path = dir.join(&name);
        let conn = read_only(&path)?;
        if schema_version(&conn)? == 0 {
            return Err(AppError::new("не журнал"));
        }
        // В копии самой первой версии уроков ещё нет.
        let count = |sql: &str| conn.query_row(sql, [], |r| r.get(0)).unwrap_or(0);
        Ok(JournalCopy {
            made: made(&name).unwrap_or_default(),
            kind: match () {
                _ if name.contains("до-обновления") => CopyKind::BeforeUpdate,
                _ if name.contains(BEFORE_RESTORE) => CopyKind::BeforeRestore,
                _ if name.contains(BEFORE_DELETE) => CopyKind::BeforeDelete,
                _ if name.contains(OLD_JOURNAL) => CopyKind::OldJournal,
                _ => CopyKind::Daily,
            },
            size: std::fs::metadata(&path)?.len(),
            classes: count("SELECT COUNT(*) FROM classes WHERE archived = 0"),
            lessons: count("SELECT COUNT(*) FROM lessons"),
            name,
        })
    };
    let mut copies = Copies { failure: FAILURE.lock().unwrap_or_else(|e| e.into_inner()).clone(), ..Default::default() };
    for name in names(&dir).into_iter().rev() {
        match read(name) {
            Ok(copy) => copies.list.push(copy),
            Err(_) => copies.unreadable += 1,
        }
    }
    copies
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

/// Заменяет содержимое базы одной транзакцией: при сбое остаётся прежнее.
fn pour(from: &Connection, to: &Path) -> AppResult<()> {
    let mut to = Connection::open(to)?;
    to.busy_timeout(Duration::from_secs(10))?;
    let result = Backup::new(from, &mut to)?.step(-1)?;
    if result != StepResult::Done {
        return Err(AppError::internal("Журнал занят другой программой. Закройте её и попробуйте ещё раз."));
    }
    Ok(())
}

/// Таблицы и поля базы.
fn columns(conn: &Connection) -> AppResult<HashSet<(String, String)>> {
    let mut stmt = conn.prepare("SELECT m.name, c.name FROM sqlite_master m JOIN pragma_table_info(m.name) c WHERE m.type = 'table'")?;
    let list = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
    Ok(list)
}

/// Файл, в котором копия готовится к восстановлению. Удаляется, если до замены не дошло.
struct Prepared(PathBuf);

impl Prepared {
    fn beside(journal: &Path) -> Self {
        Self(journal.with_file_name("journal-восстановление.tmp"))
    }

    fn clean(&self) {
        for suffix in ["", "-wal", "-shm", "-journal"] {
            let mut path = self.0.as_os_str().to_owned();
            path.push(suffix);
            let _ = std::fs::remove_file(path);
        }
    }
}

impl Drop for Prepared {
    fn drop(&mut self) {
        self.clean();
    }
}

/// Всё, что может не получиться, делается в стороне от журнала: обновление старой версии, проверка
/// состава, завершение уроков, шедших в момент копии (иначе ожили бы сданные работы и старые подписи).
fn prepare(journal: &Path, name: &str, now: u64) -> AppResult<Prepared> {
    let copy = open_copy(journal, name)?;
    let ready = Prepared::beside(journal);
    ready.clean();
    let failed = |e: AppError| {
        if e.0 == NO_SPACE {
            return e;
        }
        eprintln!("копия {name} не годится: {e}");
        AppError("Не удалось восстановить журнал из этой копии. Журнал остался прежним.".into(), ErrorKind::Internal)
    };
    let run = || -> AppResult<()> {
        pour(&copy, &ready.0)?;
        let j = Journal::init(Connection::open(&ready.0)?)?;
        let sample = Connection::open_in_memory()?;
        migrate(&sample)?;
        if !columns(&sample)?.is_subset(&columns(&j.conn())?) {
            return Err(AppError::internal("в копии нет нужных таблиц"));
        }
        let open: Vec<String> =
            j.conn().prepare("SELECT id FROM lessons WHERE ended_at IS NULL")?.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
        for id in open {
            j.end_lesson(&id, now)?;
        }
        // Всё в одном файле и на диске: дальше его переименуют или прочитают.
        j.conn().query_row("PRAGMA journal_mode = DELETE", [], |_| Ok(()))?;
        drop(j);
        std::fs::File::options().write(true).open(&ready.0)?.sync_all()?;
        Ok(())
    };
    run().map_err(failed)?;
    Ok(ready)
}

/// Дневные копии прежнего журнала выходят из очереди: копии нового их не вытеснят.
/// Метка замены в имени: у каждого заменённого журнала свой счёт копий.
fn keep_old_copies(journal: &Path) {
    let dir = backups_dir(journal);
    let mark = crate::now_ms();
    for name in names(&dir) {
        if let Some(start) = name.strip_suffix(&format!("-{DAY}.db")) {
            let _ = std::fs::rename(dir.join(&name), dir.join(format!("{start}-{OLD_JOURNAL}-{mark}.db")));
        }
    }
    // Номер замены — всё, что после вида; у копий прежних версий программы он пустой.
    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for name in names(&dir) {
        if let Some((_, mark)) = name.split_once(OLD_JOURNAL) {
            groups.entry(mark.to_string()).or_default().push(name);
        }
    }
    for (i, copies) in groups.values().rev().enumerate() {
        let keep = if i == 0 { KEEP_DAYS } else { KEEP_OLDER_JOURNAL };
        for name in copies.iter().rev().skip(keep) {
            let _ = std::fs::remove_file(dir.join(name));
        }
    }
}

/// Копии перед действием: последние `KEEP_LAST` и первая за каждый из недавних дней.
fn prune_series(dir: &Path, kind: &str, fresh: &Path) {
    let list: Vec<String> = names(dir).into_iter().filter(|n| n.ends_with(&format!("-{kind}.db"))).collect();
    let day = |name: &str| made(name).unwrap_or_default().chars().take(10).collect::<String>();
    let days: BTreeSet<String> = list.iter().map(|n| day(n)).collect();
    let recent: Vec<&String> = days.iter().rev().take(KEEP_FIRST_DAYS).collect();
    for (i, name) in list.iter().enumerate() {
        let first = i == 0 || day(&list[i - 1]) != day(name);
        let keep = i + KEEP_LAST >= list.len() || (first && recent.contains(&&day(name)));
        if !keep && dir.join(name) != fresh {
            let _ = std::fs::remove_file(dir.join(name));
        }
    }
}

/// Переименования в папке — на диск. На Windows папку так не открыть, там это делает сама система.
fn sync_folder(file: &Path) {
    if let Some(dir) = file.parent().filter(|_| cfg!(unix)) {
        let _ = std::fs::File::open(dir).and_then(|d| d.sync_all());
    }
}

/// Открывает журнал при запуске. Файла нет, а копии или отложенный повреждённый файл есть —
/// журнал потерян (замена оборвалась на полпути): молча начинать с нуля нельзя.
pub fn open(journal: &Path) -> AppResult<Journal> {
    let aside = || {
        let list = journal.parent().and_then(|dir| std::fs::read_dir(dir).ok());
        list.into_iter().flatten().flatten().any(|e| file_name(&e).is_some_and(|n| n.starts_with("journal-повреждён-")))
    };
    if !journal.exists() && (aside() || !names(&backups_dir(journal)).is_empty()) {
        return Err(damaged("файла нет на месте"));
    }
    // Остатки прошлых обрывов: восстановление и копирование заново начнут с чистого места.
    Prepared::beside(journal).clean();
    remove_unfinished(&backups_dir(journal));
    Journal::open(journal)
}

/// Освобождает место журнала: повреждённый файл — в сторону, вместе с его WAL.
fn clear_place(journal: &Path) -> AppResult<()> {
    // Откладывать уже нечего, если прошлая попытка оборвалась после переноса файла.
    if journal.exists() {
        set_aside_damaged(journal)?;
    }
    // Чужой WAL испортил бы файл, который сейчас встанет на это место.
    for suffix in ["-wal", "-shm", "-journal"] {
        let mut from = journal.as_os_str().to_owned();
        from.push(suffix);
        if Path::new(&from).exists() {
            std::fs::rename(&from, journal.with_file_name(format!("journal-повреждён-{}.db{suffix}", crate::now_ms())))?;
        }
    }
    Ok(())
}

/// Журнал не открывается: повреждённый файл — в сторону, на его место — пустой журнал.
pub fn start_new(journal: &Path) -> AppResult<()> {
    let _busy = busy();
    clear_place(journal)?;
    keep_old_copies(journal);
    Journal::open(journal)?;
    Ok(())
}

/// То же, но на место повреждённого файла встаёт копия.
pub fn restore_damaged(journal: &Path, name: &str, now: u64) -> AppResult<()> {
    let _busy = busy();
    let ready = prepare(journal, name, now)?;
    clear_place(journal)?;
    // До замены: обрыв сразу после неё не должен оставить копии прежнего журнала в общей очереди.
    keep_old_copies(journal);
    std::fs::rename(&ready.0, journal)?;
    sync_folder(journal);
    Ok(())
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

/// Есть ли сегодняшняя копия этого вида, сделанная после последнего урока.
fn covered(conn: &Connection, journal: &Path, kind: &str) -> AppResult<bool> {
    let (ended, today): (i64, String) = conn.query_row(
        "SELECT (SELECT COALESCE(MAX(ended_at), 0) FROM lessons), strftime('%Y-%m-%d', 'now', 'localtime')",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    // Часы перевели назад: конец урока «в будущем» не должен вызывать копию за копией.
    let ended = ended.min(crate::now_ms() as i64);
    let dir = backups_dir(journal);
    Ok(names(&dir).iter().any(|name| {
        let saved = std::fs::metadata(dir.join(name)).and_then(|m| m.modified()).ok();
        let saved = saved.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64);
        name.starts_with(&format!("journal-{today}")) && name.ends_with(&format!("-{kind}.db")) && saved >= ended
    }))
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
        let empty: bool = conn
            .query_row("SELECT NOT EXISTS (SELECT 1 FROM classes) AND NOT EXISTS (SELECT 1 FROM lessons)", [], |r| r.get(0))?;
        if empty || covered(&conn, &path, DAY)? {
            return Ok(None);
        }
        let copy = backup(&conn, &path, DAY)?;
        prune_days(&backups_dir(&path), &copy);
        Ok(Some(copy))
    }

    fn changes(&self) -> AppResult<i64> {
        Ok(self.conn().query_row("SELECT total_changes()", [], |r| r.get(0))?)
    }

    fn saved(&self) -> MutexGuard<'_, Option<i64>> {
        self.saved_changes.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Копия перед удалением работ и уроков. Не нужна, если с прошлой в журнале ничего не меняли, кроме удалений.
    pub fn backup_before_delete(&self) -> AppResult<()> {
        let _busy = busy();
        let changes = self.changes()?;
        if *self.saved() == Some(changes) {
            return Ok(());
        }
        let path = self.path()?;
        let copy = backup(&read_only(&path)?, &path, BEFORE_DELETE)?;
        prune_series(&backups_dir(&path), BEFORE_DELETE, &copy);
        *self.saved() = Some(changes);
        Ok(())
    }

    /// Удаление с копией перед ним. Серия удалений подряд обходится одной копией — в ней есть всё удалённое.
    pub fn deleting<T>(&self, delete: impl FnOnce(&Self) -> AppResult<T>) -> AppResult<T> {
        self.backup_before_delete()?;
        // Соединение держим: чужая запись между удалением и отметкой осталась бы без копии.
        let _conn = self.conn();
        let nothing_new = *self.saved() == Some(self.changes()?);
        let result = delete(self)?;
        if nothing_new {
            *self.saved() = Some(self.changes()?);
        }
        Ok(result)
    }

    /// Возвращает журнал к копии. Нынешнее состояние перед этим тоже копируется.
    pub fn restore(&self, name: &str, now: u64) -> AppResult<()> {
        let _busy = busy();
        let no_lesson = || match self.active_lesson()? {
            Some(_) => Err(AppError::new("Идёт урок — сначала завершите его")),
            None => Ok(()),
        };
        no_lesson()?;
        let path = self.path()?;
        let ready = prepare(&path, name, now)?;
        // Соединение не отпускаем: между проверкой, копией и заменой никто не должен записать.
        let conn = self.conn();
        no_lesson()?;
        let before = backup(&conn, &path, BEFORE_RESTORE).map_err(|e| match e.1 {
            ErrorKind::Damaged => AppError("Журнал повреждён. Перезапустите программу — она предложит восстановить его из копии.".into(), e.1),
            _ => e,
        })?;
        if let Err(e) = read_only(&ready.0).and_then(|from| pour(&from, &path)) {
            // Журнал прежний — лишняя копия не нужна.
            let _ = std::fs::remove_file(&before);
            return Err(e);
        }
        // WAL вырос на размер журнала. Не сожмётся — не беда.
        let _ = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
        self.work_doc_cache.lock().unwrap_or_else(|e| e.into_inner()).clear();
        *self.saved() = None;
        prune_series(&backups_dir(&path), BEFORE_RESTORE, &before);
        Ok(())
    }
}

pub fn watch(journal: Arc<Journal>) {
    std::thread::spawn(move || loop {
        let result = journal.daily_backup();
        if let Err(e) = &result {
            eprintln!("копия журнала не сделана: {e}");
        }
        // Идёт урок — копии всё ещё нет, прежняя неудача остаётся на виду.
        let waiting = matches!(result, Ok(None)) && journal.active_lesson().is_ok_and(|l| l.is_some());
        if !waiting {
            *FAILURE.lock().unwrap_or_else(|e| e.into_inner()) = result.err().map(|e| e.0);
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
        let list = list(&path).list;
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
        let name = list(&path).list[0].name.clone();
        j.restore(&name, 3000).unwrap();
        assert_eq!(classes(&j), ["5А"]);
        assert!(j.active_lesson().unwrap().is_none());
        // Прежнее состояние — в списке копий.
        let undo = list(&path).list.into_iter().find(|c| c.kind == CopyKind::BeforeRestore).unwrap();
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
        assert_eq!((list(&path).list.len(), list(&path).unreadable), (1, 1));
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
        assert!(restore_damaged(&path, &copy, 5000).is_err());
        drop(j);
        std::fs::write(&path, "это не база данных ".repeat(200)).unwrap();
        assert!(Journal::open(&path).is_err());
        restore_damaged(&path, &copy, 5000).unwrap();
        assert_eq!(classes(&Journal::open(&path).unwrap()), ["5А"]);
        assert!(std::fs::read_dir(path.parent().unwrap()).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().contains("повреждён")));
    }

    /// Замена журнала не должна стоить его последних копий.
    #[test]
    fn copies_of_the_old_journal_survive_a_new_one() {
        let (_dir, path, j) = journal();
        j.create_class("ценный", 1).unwrap();
        j.daily_backup().unwrap().unwrap();
        drop(j);
        std::fs::write(&path, "это не база данных ".repeat(200)).unwrap();
        start_new(&path).unwrap();
        let j = Journal::open(&path).unwrap();
        j.create_class("новый", 1).unwrap();
        j.daily_backup().unwrap().unwrap();
        let list = list(&path).list;
        assert_eq!(list.iter().filter(|c| c.kind == CopyKind::OldJournal).count(), 1);
        let old = list.iter().find(|c| c.kind == CopyKind::OldJournal).unwrap();
        j.restore(&old.name, 1).unwrap();
        assert_eq!(classes(&j), ["ценный"]);
    }

    #[test]
    fn deleted_lesson_can_be_returned() {
        let (_dir, path, j) = journal();
        let l = j.start_lesson(LessonMode::Open, None, None, 1000).unwrap();
        j.end_lesson(&l.id, 2000).unwrap();
        j.daily_backup().unwrap();
        j.backup_before_delete().unwrap();
        j.backup_before_delete().unwrap();
        j.delete_lesson(&l.id).unwrap();
        let next = j.start_lesson(LessonMode::Open, None, None, 3000).unwrap();
        j.end_lesson(&next.id, crate::now_ms()).unwrap();
        j.daily_backup().unwrap();
        let kept: Vec<_> = list(&path).list.into_iter().filter(|c| c.kind == CopyKind::BeforeDelete).collect();
        assert_eq!(kept.len(), 1);
        j.restore(&kept[0].name, 4000).unwrap();
        assert!(j.lesson(&l.id).unwrap().is_some());
    }

    /// Копия посреди урока: ни после обычного возврата, ни после повреждения урок не идёт — даже если часы отстали.
    #[test]
    fn lesson_from_the_copy_is_over() {
        let (_dir, path, j) = journal();
        j.start_lesson(LessonMode::Open, None, None, 9_000_000).unwrap();
        let copy = backup(&j.conn(), &path, DAY).unwrap().file_name().unwrap().to_str().unwrap().to_string();
        drop(j);
        std::fs::write(&path, "это не база данных ".repeat(200)).unwrap();
        restore_damaged(&path, &copy, 5000).unwrap();
        let j = Journal::open(&path).unwrap();
        assert!(j.active_lesson().unwrap().is_none());
        let copy = list(&path).list[0].name.clone();
        j.restore(&copy, 5000).unwrap();
        assert!(j.active_lesson().unwrap().is_none());
        assert!(!path.with_file_name("journal-восстановление.tmp").exists());
    }

    #[test]
    fn copy_that_cannot_be_prepared_changes_nothing() {
        let (_dir, path, j) = journal();
        j.create_class("5А", 1).unwrap();
        std::fs::create_dir_all(backups_dir(&path)).unwrap();
        // Чужая база с подходящей версией.
        let foreign = "journal-2026-01-01_10-00-00-день.db";
        let conn = Connection::open(backups_dir(&path).join(foreign)).unwrap();
        conn.execute_batch(&format!("CREATE TABLE notes (id TEXT); PRAGMA user_version = {};", crate::journal::MIGRATIONS.len())).unwrap();
        // Урок ещё идёт, а тест его работы не читается.
        let l = j.start_lesson(LessonMode::Open, None, None, 1000).unwrap();
        j.start_work(&l.id, &crate::works::tests::sample_doc(), None, &Default::default(), None, 1000).unwrap();
        let broken = backup(&j.conn(), &path, DAY).unwrap();
        Connection::open(&broken).unwrap().execute("UPDATE works SET test_snapshot = 'x'", []).unwrap();
        j.end_lesson(&l.id, 2000).unwrap();
        // Копия более новой программы.
        let newer = "journal-2026-01-03_10-00-00-день.db";
        Connection::open(backups_dir(&path).join(newer)).unwrap().execute_batch("PRAGMA user_version = 9999").unwrap();
        for name in [foreign, broken.file_name().unwrap().to_str().unwrap(), newer] {
            assert!(j.restore(name, 3000).is_err(), "{name}");
            assert_eq!(classes(&j), ["5А"]);
            assert_eq!(list(&path).list.iter().filter(|c| c.kind == CopyKind::BeforeRestore).count(), 0);
        }
        assert!(j.lesson(&l.id).unwrap().unwrap().ended_at.is_some());
    }

    #[test]
    fn copies_made_in_one_second_do_not_replace_each_other() {
        let (_dir, path, j) = journal();
        let made: HashSet<_> = (0..3).map(|_| backup(&j.conn(), &path, BEFORE_RESTORE).unwrap()).collect();
        assert_eq!((made.len(), list(&path).list.len()), (3, 3));
    }

    #[test]
    fn lost_journal_is_not_silently_replaced_by_an_empty_one() {
        let (_dir, path, j) = journal();
        j.create_class("5А", 1).unwrap();
        let copy = j.daily_backup().unwrap().unwrap().file_name().unwrap().to_str().unwrap().to_string();
        drop(j);
        // Замена оборвалась между двумя переименованиями; рядом остался чужой WAL.
        std::fs::rename(&path, path.with_file_name("journal-повреждён-1.db")).unwrap();
        std::fs::write(path.with_file_name("journal.db-wal"), "мусор").unwrap();
        assert!(matches!(open(&path), Err(AppError(_, ErrorKind::Damaged))));
        assert!(!path.exists());
        restore_damaged(&path, &copy, 5000).unwrap();
        assert_eq!(classes(&open(&path).unwrap()), ["5А"]);
    }

    fn copies_with(path: &Path, class: &str) -> usize {
        let dir = backups_dir(path);
        let has = |n: &String| {
            let sql = "SELECT EXISTS (SELECT 1 FROM classes WHERE name = ?1 AND archived = 0)";
            read_only(&dir.join(n)).unwrap().query_row(sql, [class], |r| r.get::<_, bool>(0)).unwrap()
        };
        names(&dir).iter().filter(|n| has(n)).count()
    }

    /// Внесённое между двумя удалениями должно попасть в копию, а подряд идущие удаления — не плодить копии.
    #[test]
    fn every_deletion_leaves_a_way_back() {
        let (_dir, path, j) = journal();
        let ids: Vec<_> = (0..4)
            .map(|i| {
                let l = j.start_lesson(LessonMode::Open, None, None, 1000 + i).unwrap();
                j.end_lesson(&l.id, 2000 + i).unwrap();
                l.id
            })
            .collect();
        j.deleting(|j| j.delete_lesson(&ids[0])).unwrap();
        j.deleting(|j| j.delete_lesson(&ids[1])).unwrap();
        assert_eq!(names(&backups_dir(&path)).len(), 1);
        j.create_class("между", 1).unwrap();
        j.deleting(|j| j.delete_lesson(&ids[2])).unwrap();
        assert_eq!((names(&backups_dir(&path)).len(), copies_with(&path, "между")), (2, 1));
        // После возврата к копии журнал другой — счёт начинается заново.
        let first = names(&backups_dir(&path))[0].clone();
        j.restore(&first, 1).unwrap();
        j.deleting(|j| j.delete_lesson(&ids[3])).unwrap();
        assert_eq!(list(&path).list.iter().filter(|c| c.kind == CopyKind::BeforeDelete).count(), 3);
    }

    /// Учитель перебирает копии одну за другой: состояние до первого возврата остаётся.
    #[test]
    fn trying_copies_keeps_the_original_state() {
        let (_dir, path, j) = journal();
        j.create_class("5А", 1).unwrap();
        let name = j.daily_backup().unwrap().unwrap().file_name().unwrap().to_str().unwrap().to_string();
        j.create_class("последний", 1).unwrap();
        for _ in 0..8 {
            j.restore(&name, 1).unwrap();
        }
        assert_eq!(copies_with(&path, "последний"), 1);
        assert_eq!(names(&backups_dir(&path)).len(), 1 + KEEP_LAST + 1);
    }

    /// Новый журнал тоже повредился: копии первого остаются.
    #[test]
    fn second_damage_keeps_copies_of_the_first_journal() {
        let (_dir, path, _) = journal();
        for class in ["первый", "второй", "третий"] {
            let j = Journal::open(&path).unwrap();
            j.create_class(class, 1).unwrap();
            for d in 1..=KEEP_DAYS {
                let copy = backup(&j.conn(), &path, DAY).unwrap();
                std::fs::rename(copy, backups_dir(&path).join(format!("journal-2026-01-{d:02}_10-00-00-{DAY}.db"))).unwrap();
            }
            drop(j);
            std::fs::write(&path, "это не база данных ".repeat(200)).unwrap();
            std::thread::sleep(Duration::from_millis(5));
            start_new(&path).unwrap();
        }
        let left = ["первый", "второй", "третий"].map(|c| copies_with(&path, c));
        assert_eq!(left, [KEEP_OLDER_JOURNAL, KEEP_OLDER_JOURNAL, KEEP_DAYS]);
        assert!(list(&path).list.iter().all(|c| c.kind == CopyKind::OldJournal));
    }
}
