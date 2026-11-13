//! Библиотека тестов: все тесты из папки «Документы/Тестор» (с подпапками)
//! и открытые из других мест; для каждого — сколько раз и когда проводился.

use crate::error::AppResult;
use crate::journal::Journal;
use crate::test_file::{read_meta, TestMeta};
use rusqlite::params;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Глубина обхода подпапок — тесты удобно раскладывать по предметам и классам.
const MAX_DEPTH: usize = 4;

#[derive(Serialize, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TestUsage {
    /// Сколько раз тест проводился как работа.
    pub count: u32,
    pub last_at: Option<u64>,
    /// Класс последнего проведения (для именного урока).
    pub last_class: Option<String>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LibraryItem {
    pub path: String,
    #[serde(flatten)]
    pub meta: TestMeta,
    pub usage: TestUsage,
}

/// Все файлы `.test` в папке (с подпапками, без скрытых).
pub fn scan_dir(dir: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            let hidden = entry.file_name().to_string_lossy().starts_with('.');
            if hidden {
                continue;
            }
            if path.is_dir() && depth < MAX_DEPTH {
                walk(&path, depth + 1, out);
            } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("test")) {
                out.push(path);
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, 0, &mut out);
    out
}

/// Один и тот же файл может прийти разными путями — сравниваем канонические.
pub(crate) fn canonical(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

impl Journal {
    /// Использование тестов по журналу: канонический путь файла → сколько раз и когда.
    pub fn test_usage(&self) -> AppResult<HashMap<PathBuf, TestUsage>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT w.source_path, w.started_at, c.name
             FROM works w
             JOIN lessons l ON l.id = w.lesson_id
             LEFT JOIN classes c ON c.id = l.class_id
             WHERE w.source_path IS NOT NULL
             ORDER BY w.started_at",
        )?;
        let rows = stmt.query_map(params![], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as u64, r.get::<_, Option<String>>(2)?))
        })?;
        let mut usage: HashMap<PathBuf, TestUsage> = HashMap::new();
        for row in rows {
            let (path, at, class) = row?;
            let u = usage.entry(canonical(Path::new(&path))).or_default();
            u.count += 1;
            u.last_at = Some(at);
            u.last_class = class;
        }
        Ok(usage)
    }
}

/// Библиотека: тесты из папки + дополнительные файлы (недавно открытые из других мест).
pub fn list(journal: &Journal, dir: &Path, extra: &[String]) -> AppResult<Vec<LibraryItem>> {
    let usage = journal.test_usage()?;
    let mut seen = HashSet::new();
    let mut items = Vec::new();
    let candidates = scan_dir(dir).into_iter().chain(extra.iter().map(PathBuf::from));
    for path in candidates {
        let key = canonical(&path);
        if !seen.insert(key.clone()) || !path.is_file() {
            continue;
        }
        // Повреждённые и чужие файлы в библиотеку не попадают.
        let Ok(meta) = read_meta(&path) else { continue };
        items.push(LibraryItem {
            path: path.to_string_lossy().into_owned(),
            meta,
            usage: usage.get(&key).cloned().unwrap_or_default(),
        });
    }
    // Свежие сверху.
    items.sort_by_key(|i| std::cmp::Reverse(i.meta.updated_at));
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lessons::LessonMode;
    use crate::test_file::save;
    use crate::works::{tests::sample_doc, WorkSettings};

    #[test]
    fn lists_folder_and_extra_files_with_usage() {
        let lib = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        std::fs::create_dir(lib.path().join("Алгебра")).unwrap();
        std::fs::create_dir(lib.path().join(".hidden")).unwrap();

        let mut doc = sample_doc();
        doc.subject = "Математика".into();
        let a = lib.path().join("Алгебра").join("Дроби.test");
        save(&a, &doc, 10).unwrap();
        doc.title = "Скрытый".into();
        save(&lib.path().join(".hidden").join("x.test"), &doc, 11).unwrap();
        doc.title = "Чужой".into();
        let b = other.path().join("Чужой.test");
        save(&b, &doc, 20).unwrap();
        std::fs::write(lib.path().join("битый.test"), "не база").unwrap();

        let j = Journal::in_memory().unwrap();
        let l = j.start_lesson(LessonMode::Open, None, None, 1).unwrap();
        let w = j.start_work(&l.id, &sample_doc(), Some(a.to_str().unwrap()), &WorkSettings::default(), None, 100).unwrap();
        j.end_work(&w.id, 200).unwrap();
        j.start_work(&l.id, &sample_doc(), Some(a.to_str().unwrap()), &WorkSettings::default(), None, 300).unwrap();

        let extra = vec![b.to_string_lossy().into_owned(), a.to_string_lossy().into_owned()];
        let items = list(&j, lib.path(), &extra).unwrap();
        let titles: Vec<_> = items.iter().map(|i| i.meta.title.as_str()).collect();
        // Скрытая папка и битый файл пропущены, дубликат пути — один раз, свежие сверху.
        assert_eq!(titles, ["Чужой", "Дроби"]);
        let drobi = &items[1];
        assert_eq!(drobi.meta.subject, "Математика");
        assert_eq!(drobi.usage.count, 2);
        assert_eq!(drobi.usage.last_at, Some(300));
        assert_eq!(items[0].usage.count, 0);
    }
}
