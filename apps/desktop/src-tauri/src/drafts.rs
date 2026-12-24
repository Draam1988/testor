//! Черновики теста: автосохранение несохранённых правок в папку программы.
//! Файл теста не меняется, пока учитель не нажал «Сохранить».

use crate::error::AppResult;
use crate::test_file::TestDoc;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    /// Путь файла теста или "new:<uuid>" для ещё не сохранённого.
    pub key: String,
    pub title: String,
    pub saved_at: u64,
    pub doc: TestDoc,
}

/// Черновик ещё не сохранённого теста — для списка в библиотеке.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DraftInfo {
    pub key: String,
    pub title: String,
    pub saved_at: u64,
}

/// Имя файла по ключу: FNV-1a без новых зависимостей.
fn file_name(key: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in key.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}.json")
}

fn path(dir: &Path, key: &str) -> PathBuf {
    dir.join(file_name(key))
}

/// Атомарно: во временный файл и переименование.
pub fn save(dir: &Path, draft: &Draft) -> AppResult<()> {
    std::fs::create_dir_all(dir)?;
    let target = path(dir, &draft.key);
    let tmp = target.with_extension("json.tmp");
    let mut file = std::fs::File::create(&tmp)?;
    std::io::Write::write_all(&mut file, &serde_json::to_vec(draft)?)?;
    // Без этого после отключения питания на месте черновика мог бы остаться пустой файл.
    file.sync_all()?;
    drop(file);
    std::fs::rename(&tmp, &target)?;
    Ok(())
}

/// Повреждённый файл черновика игнорируется.
pub fn load(dir: &Path, key: &str) -> AppResult<Option<Draft>> {
    match std::fs::read(path(dir, key)) {
        Ok(bytes) => Ok(serde_json::from_slice::<Draft>(&bytes).ok().filter(|d| d.key == key)),
        Err(_) => Ok(None),
    }
}

pub fn remove(dir: &Path, key: &str) -> AppResult<()> {
    let _ = std::fs::remove_file(path(dir, key));
    Ok(())
}

/// Черновики ещё не сохранённых тестов (ключ "new:*"), свежие сверху.
pub fn list_new(dir: &Path) -> AppResult<Vec<DraftInfo>> {
    list(dir, |key| key.starts_with("new:"))
}

/// То же и черновики тестов, чьих файлов нет на месте: файл переименовали или перенесли,
/// и открыть черновик вместе с ним уже нельзя.
pub fn list_homeless(dir: &Path) -> AppResult<Vec<DraftInfo>> {
    let mut all = list_new(dir)?;
    all.extend(list(dir, |key| !key.starts_with("new:") && !Path::new(key).exists())?);
    all.sort_by_key(|d| std::cmp::Reverse(d.saved_at));
    Ok(all)
}

fn list(dir: &Path, wanted: impl Fn(&str) -> bool) -> AppResult<Vec<DraftInfo>> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Ok(Vec::new()) };
    let mut list: Vec<DraftInfo> = entries
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| std::fs::read(e.path()).ok())
        .filter_map(|b| serde_json::from_slice::<Draft>(&b).ok())
        .filter(|d| wanted(&d.key))
        .map(|d| DraftInfo { key: d.key, title: d.title, saved_at: d.saved_at })
        .collect();
    list.sort_by_key(|d| std::cmp::Reverse(d.saved_at));
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn doc(title: &str) -> TestDoc {
        TestDoc {
            title: title.into(),
            subject: String::new(),
            author: String::new(),
            grade_level: String::new(),
            difficulty: String::new(),
            created_at: 0,
            updated_at: 0,
            settings: serde_json::json!({}),
            questions: vec![],
            variants: vec![],
            assets: BTreeMap::new(),
        }
    }

    fn draft(key: &str, title: &str, at: u64) -> Draft {
        Draft { key: key.into(), title: title.into(), saved_at: at, doc: doc(title) }
    }

    #[test]
    fn save_load_remove() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(dir.path(), "/t/a.test").unwrap(), None);
        save(dir.path(), &draft("/t/a.test", "A", 1)).unwrap();
        save(dir.path(), &draft("/t/a.test", "A2", 2)).unwrap();
        assert_eq!(load(dir.path(), "/t/a.test").unwrap().unwrap().title, "A2");
        remove(dir.path(), "/t/a.test").unwrap();
        assert_eq!(load(dir.path(), "/t/a.test").unwrap(), None);
    }

    #[test]
    fn different_keys_different_files_and_new_listed() {
        let dir = tempfile::tempdir().unwrap();
        save(dir.path(), &draft("/t/a.test", "A", 1)).unwrap();
        save(dir.path(), &draft("/t/b.test", "B", 2)).unwrap();
        save(dir.path(), &draft("new:1", "Новый 1", 3)).unwrap();
        save(dir.path(), &draft("new:2", "Новый 2", 5)).unwrap();
        assert_ne!(file_name("/t/a.test"), file_name("/t/b.test"));
        let list = list_new(dir.path()).unwrap();
        assert_eq!(list.iter().map(|d| d.key.as_str()).collect::<Vec<_>>(), vec!["new:2", "new:1"]);
    }

    #[test]
    fn draft_of_a_renamed_test_is_listed() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Дроби.test");
        std::fs::write(&file, b"x").unwrap();
        let drafts = dir.path().join("drafts");
        save(&drafts, &draft(file.to_str().unwrap(), "Дроби", 1)).unwrap();
        save(&drafts, &draft("new:1", "Новый", 2)).unwrap();
        let titles = || list_homeless(&drafts).unwrap().into_iter().map(|d| d.title).collect::<Vec<_>>();
        assert_eq!(titles(), ["Новый"]);
        std::fs::rename(&file, dir.path().join("Дроби 5А.test")).unwrap();
        assert_eq!(titles(), ["Новый", "Дроби"]);
    }

    #[test]
    fn broken_draft_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(file_name("/t/a.test")), b"{ not json").unwrap();
        assert_eq!(load(dir.path(), "/t/a.test").unwrap(), None);
        assert!(list_new(dir.path()).unwrap().is_empty());
    }
}
