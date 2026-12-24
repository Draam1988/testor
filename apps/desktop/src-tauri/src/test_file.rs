//! Файл теста `*.test` — база SQLite с содержимым одного теста (без результатов).

use crate::error::{AppError, AppResult};
use crate::foreign;
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Метка файла Тестора в заголовке SQLite (PRAGMA application_id): "TSTR".
pub const APPLICATION_ID: i32 = 0x5453_5452;
/// Версия схемы файла (PRAGMA user_version). Повышается при несовместимых изменениях.
pub const SCHEMA_VERSION: i32 = 1;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TestDoc {
    pub title: String,
    #[serde(default)]
    pub subject: String,
    #[serde(default)]
    pub author: String,
    /// Класс или параллель, для которой тест: «5», «5–6», «10 профиль».
    #[serde(default)]
    pub grade_level: String,
    /// Сложность: "basic" | "medium" | "hard" | "" (не указана).
    #[serde(default)]
    pub difficulty: String,
    #[serde(default)]
    pub created_at: u64,
    #[serde(default)]
    pub updated_at: u64,
    /// Параметры запуска работы по умолчанию (таймер, перемешивание и т.п.).
    #[serde(default = "empty_object")]
    pub settings: serde_json::Value,
    pub questions: Vec<Question>,
    /// Варианты теста. Пусто — вариант один (все вопросы). Иначе у каждого свой набор заданий:
    /// состав и порядок — `question_ids`, а `questions` — общий список всех вопросов.
    #[serde(default)]
    pub variants: Vec<Variant>,
    /// Картинки: id → данные. Сохраняются только те, на которые есть ссылки.
    #[serde(default)]
    pub assets: BTreeMap<String, Asset>,
}

/// Вариант теста: свой набор заданий.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Variant {
    pub id: String,
    pub name: String,
    pub question_ids: Vec<String>,
}

impl TestDoc {
    /// Один и тот же рисунок, загруженный дважды, получает один id: ученик их не различит.
    pub fn unify_images(&mut self) {
        let mut first: HashMap<&str, &String> = HashMap::new();
        let mut same: HashMap<String, String> = HashMap::new();
        for (id, asset) in &self.assets {
            match first.get(asset.data.as_str()) {
                Some(known) => {
                    same.insert(id.clone(), (*known).clone());
                }
                None => {
                    first.insert(&asset.data, id);
                }
            }
        }
        if same.is_empty() {
            return;
        }
        let rename = |id: &mut Option<String>| {
            if let Some(known) = id.as_ref().and_then(|id| same.get(id)) {
                *id = Some(known.clone());
            }
        };
        for q in &mut self.questions {
            rename(&mut q.image_id);
            q.options.iter_mut().for_each(|o| rename(&mut o.image_id));
            rename_image_ids(&mut q.data, &same);
        }
    }

    /// Вопросы варианта в его порядке; если вариантов нет — все вопросы.
    pub fn variant_questions(&self, variant_id: Option<&str>) -> Vec<&Question> {
        match (variant_id, self.variants.is_empty()) {
            (_, true) => self.questions.iter().collect(),
            (id, false) => {
                let v = id.and_then(|id| self.variants.iter().find(|v| v.id == id)).unwrap_or(&self.variants[0]);
                v.question_ids.iter().filter_map(|qid| self.questions.iter().find(|q| &q.id == qid)).collect()
            }
        }
    }

    /// Приводит варианты в порядок: лишние id убираются, вопрос без варианта попадает в первый,
    /// вопрос не входит в два варианта сразу. Один вариант равносилен «без вариантов».
    pub fn normalize_variants(&mut self) {
        if self.variants.len() < 2 {
            self.variants.clear();
            return;
        }
        let known: HashSet<String> = self.questions.iter().map(|q| q.id.clone()).collect();
        let mut seen: HashSet<String> = HashSet::new();
        for v in &mut self.variants {
            v.question_ids.retain(|id| known.contains(id) && seen.insert(id.clone()));
        }
        let orphans: Vec<String> = self.questions.iter().map(|q| q.id.clone()).filter(|id| !seen.contains(id)).collect();
        self.variants[0].question_ids.extend(orphans);
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    pub id: String,
    /// "single" | "multiple" | "truefalse" | "short"; новые типы — без смены схемы.
    #[serde(rename = "type")]
    pub kind: String,
    pub text: String,
    #[serde(default)]
    pub image_id: Option<String>,
    pub points: f64,
    /// Настройки, специфичные для типа вопроса.
    #[serde(default = "empty_object")]
    pub data: serde_json::Value,
    pub options: Vec<AnswerOption>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AnswerOption {
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub image_id: Option<String>,
    pub correct: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Asset {
    pub mime: String,
    /// Содержимое в base64 — так картинки передаются в интерфейс.
    pub data: String,
}

fn empty_object() -> serde_json::Value {
    serde_json::Value::Object(Default::default())
}

const SCHEMA: &str = "
CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE questions (
    id TEXT PRIMARY KEY,
    pos INTEGER NOT NULL,
    type TEXT NOT NULL,
    text TEXT NOT NULL,
    image_id TEXT,
    points REAL NOT NULL,
    data TEXT NOT NULL
);
CREATE TABLE options (
    id TEXT PRIMARY KEY,
    question_id TEXT NOT NULL REFERENCES questions(id),
    pos INTEGER NOT NULL,
    text TEXT NOT NULL,
    image_id TEXT,
    correct INTEGER NOT NULL
);
CREATE TABLE assets (id TEXT PRIMARY KEY, mime TEXT NOT NULL, data BLOB NOT NULL);
";

/// Подменяет id картинок в настройках типа.
fn rename_image_ids(v: &mut serde_json::Value, same: &HashMap<String, String>) {
    match v {
        serde_json::Value::Object(map) => {
            for (k, x) in map.iter_mut() {
                match x {
                    serde_json::Value::String(id) if k.ends_with("imageId") || k.ends_with("ImageId") => {
                        if let Some(first) = same.get(id.as_str()) {
                            *id = first.clone();
                        }
                    }
                    _ => rename_image_ids(x, same),
                }
            }
        }
        serde_json::Value::Array(items) => items.iter_mut().for_each(|x| rename_image_ids(x, same)),
        _ => {}
    }
}

/// Картинки в настройках типа: любые строковые поля, имя которых оканчивается на `imageId`.
fn collect_image_ids(v: &serde_json::Value, out: &mut HashSet<String>) {
    match v {
        serde_json::Value::Object(map) => {
            for (k, x) in map {
                match x {
                    serde_json::Value::String(id) if k.ends_with("imageId") || k.ends_with("ImageId") => {
                        out.insert(id.clone());
                    }
                    _ => collect_image_ids(x, out),
                }
            }
        }
        serde_json::Value::Array(items) => items.iter().for_each(|x| collect_image_ids(x, out)),
        _ => {}
    }
}

fn question_images(q: &Question, out: &mut HashSet<String>) {
    out.extend(q.image_id.clone());
    out.extend(q.options.iter().filter_map(|o| o.image_id.clone()));
    collect_image_ids(&q.data, out);
}

fn uses_image(q: &Question, id: &str) -> bool {
    let mut used = HashSet::new();
    question_images(q, &mut used);
    used.contains(id)
}

/// Сохраняет тест. Пишет во временный файл рядом и атомарно переименовывает,
/// чтобы сбой посреди записи не испортил существующий файл.
pub fn save(path: &Path, doc: &TestDoc, now: u64) -> AppResult<TestDoc> {
    let mut doc = doc.clone();
    doc.normalize_variants();
    if doc.created_at == 0 {
        doc.created_at = now;
    }
    doc.updated_at = now;

    let mut used: HashSet<String> = HashSet::new();
    doc.questions.iter().for_each(|q| question_images(q, &mut used));
    doc.assets.retain(|id, _| used.contains(id));

    let tmp = tmp_path(path);
    let _ = std::fs::remove_file(&tmp);
    // Записанное сначала читается: тест, который потом не откроется, не должен заменить прежний файл.
    let result = write_db(&tmp, &doc).and_then(|_| load(&tmp)).and_then(|_| Ok(std::fs::rename(&tmp, path)?));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result.map(|_| doc)
}

fn tmp_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp");
    path.with_file_name(name)
}

fn write_db(path: &Path, doc: &TestDoc) -> AppResult<()> {
    let mut conn = Connection::open(path)?;
    conn.pragma_update(None, "application_id", APPLICATION_ID)?;
    conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    conn.execute_batch(SCHEMA)?;

    let tx = conn.transaction()?;
    {
        let mut meta = tx.prepare("INSERT INTO meta (key, value) VALUES (?1, ?2)")?;
        meta.execute(params!["title", doc.title])?;
        meta.execute(params!["subject", doc.subject])?;
        meta.execute(params!["author", doc.author])?;
        meta.execute(params!["grade_level", doc.grade_level])?;
        meta.execute(params!["difficulty", doc.difficulty])?;
        meta.execute(params!["created_at", doc.created_at.to_string()])?;
        meta.execute(params!["updated_at", doc.updated_at.to_string()])?;
        meta.execute(params!["settings", doc.settings.to_string()])?;
        if !doc.variants.is_empty() {
            meta.execute(params!["variants", serde_json::to_string(&doc.variants)?])?;
        }

        let mut q_stmt = tx.prepare(
            "INSERT INTO questions (id, pos, type, text, image_id, points, data)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )?;
        let mut o_stmt = tx.prepare(
            "INSERT INTO options (id, question_id, pos, text, image_id, correct)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )?;
        for (qi, q) in doc.questions.iter().enumerate() {
            q_stmt.execute(params![
                q.id,
                qi as i64,
                q.kind,
                q.text,
                q.image_id,
                q.points,
                q.data.to_string()
            ])?;
            for (oi, o) in q.options.iter().enumerate() {
                o_stmt.execute(params![o.id, q.id, oi as i64, o.text, o.image_id, o.correct])?;
            }
        }

        let mut a_stmt = tx.prepare("INSERT INTO assets (id, mime, data) VALUES (?1, ?2, ?3)")?;
        for (id, a) in &doc.assets {
            let bytes = B64
                .decode(&a.data)
                .map_err(|_| AppError::new("Повреждённая картинка в тесте"))?;
            a_stmt.execute(params![id, a.mime, bytes])?;
        }
    }
    tx.commit()?;
    Ok(())
}

pub fn load(path: &Path) -> AppResult<TestDoc> {
    if !path.exists() {
        return Err(AppError::new("Файл не найден"));
    }
    let conn = foreign::open_test(path)?;
    let (mut doc, pictures) = read(&conn).map_err(foreign::broken)?;
    for (id, mime, bytes) in pictures {
        let asset = foreign::image(&mime, &bytes).map_err(|e| {
            let place = doc.questions.iter().position(|q| uses_image(q, &id)).map_or("Картинка теста".into(), |i| format!("Вопрос {}", i + 1));
            AppError::new(format!("{place}: {}", e.0))
        })?;
        doc.assets.insert(id, asset);
    }
    doc.normalize_variants();
    Ok(doc)
}

/// Картинка в файле: id, записанный вид, байты.
type Picture = (String, String, Vec<u8>);

/// Содержимое файла; картинки — отдельно, они ещё не проверены.
fn read(conn: &Connection) -> rusqlite::Result<(TestDoc, Vec<Picture>)> {
    let meta: BTreeMap<String, String> = conn
        .prepare("SELECT key, value FROM meta NOT INDEXED")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let get = |k: &str| meta.get(k).cloned().unwrap_or_default();
    let num = |k: &str| get(k).parse::<u64>().unwrap_or(0);

    let mut options: BTreeMap<String, Vec<AnswerOption>> = BTreeMap::new();
    let mut o_stmt =
        conn.prepare("SELECT question_id, id, text, image_id, correct FROM options NOT INDEXED ORDER BY pos")?;
    let rows = o_stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            AnswerOption {
                id: r.get(1)?,
                text: r.get(2)?,
                image_id: r.get(3)?,
                correct: r.get(4)?,
            },
        ))
    })?;
    for row in rows {
        let (qid, opt) = row?;
        options.entry(qid).or_default().push(opt);
    }

    let mut q_stmt = conn
        .prepare("SELECT id, type, text, image_id, points, data FROM questions NOT INDEXED ORDER BY pos")?;
    let questions = q_stmt
        .query_map([], |r| {
            let id: String = r.get(0)?;
            let data: String = r.get(5)?;
            Ok(Question {
                options: options.remove(&id).unwrap_or_default(),
                id,
                kind: r.get(1)?,
                text: r.get(2)?,
                image_id: r.get(3)?,
                points: Some(r.get::<_, f64>(4)?).filter(|p| p.is_finite()).unwrap_or(0.0),
                data: serde_json::from_str(&data).unwrap_or_else(|_| empty_object()),
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut a_stmt = conn.prepare("SELECT id, mime, data FROM assets NOT INDEXED")?;
    let pictures = a_stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?;

    let doc = TestDoc {
        title: get("title"),
        subject: get("subject"),
        author: get("author"),
        grade_level: get("grade_level"),
        difficulty: get("difficulty"),
        created_at: num("created_at"),
        updated_at: num("updated_at"),
        settings: serde_json::from_str(&get("settings")).unwrap_or_else(|_| empty_object()),
        questions,
        variants: serde_json::from_str(&get("variants")).unwrap_or_default(),
        assets: BTreeMap::new(),
    };
    Ok((doc, pictures))
}

/// Карточка теста для библиотеки — без вопросов и картинок, читается быстро.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TestMeta {
    pub title: String,
    pub subject: String,
    pub grade_level: String,
    pub difficulty: String,
    /// Вопросов в одном (первом) варианте.
    pub question_count: u32,
    /// Сколько вариантов у теста (1 — без вариантов).
    pub variant_count: u32,
    pub updated_at: u64,
}

pub fn read_meta(path: &Path) -> AppResult<TestMeta> {
    let conn = foreign::open_card(path)?;
    read_card(&conn).map_err(foreign::broken)
}

fn read_card(conn: &Connection) -> rusqlite::Result<TestMeta> {
    let meta: BTreeMap<String, String> = conn
        .prepare("SELECT key, value FROM meta NOT INDEXED")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let get = |k: &str| meta.get(k).cloned().unwrap_or_default();
    let mut question_count: u32 = conn.query_row("SELECT COUNT(*) FROM questions NOT INDEXED", [], |r| r.get(0))?;
    let variants: Vec<Variant> = serde_json::from_str(&get("variants")).unwrap_or_default();
    if variants.len() >= 2 {
        question_count = variants[0].question_ids.len() as u32;
    }
    Ok(TestMeta {
        variant_count: variants.len().max(1) as u32,
        title: get("title"),
        subject: get("subject"),
        grade_level: get("grade_level"),
        difficulty: get("difficulty"),
        question_count,
        updated_at: get("updated_at").parse().unwrap_or(0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> TestDoc {
        let mut assets = BTreeMap::new();
        assets.insert(
            "img1".into(),
            Asset { mime: "image/png".into(), data: B64.encode([1u8, 2, 3]) },
        );
        assets.insert(
            "unused".into(),
            Asset { mime: "image/png".into(), data: B64.encode([9u8]) },
        );
        TestDoc {
            title: "Дроби".into(),
            subject: "Математика".into(),
            author: String::new(),
            grade_level: "5".into(),
            difficulty: "medium".into(),
            created_at: 0,
            updated_at: 0,
            settings: serde_json::json!({ "timerMinutes": 15 }),
            questions: vec![
                Question {
                    id: "q1".into(),
                    kind: "single".into(),
                    text: "1/2 + 1/4 = ?".into(),
                    image_id: Some("img1".into()),
                    points: 1.0,
                    data: empty_object(),
                    options: vec![
                        AnswerOption { id: "a".into(), text: "3/4".into(), image_id: None, correct: true },
                        AnswerOption { id: "b".into(), text: "2/6".into(), image_id: None, correct: false },
                    ],
                },
                Question {
                    id: "q2".into(),
                    kind: "multiple".into(),
                    text: "Чётные?".into(),
                    image_id: None,
                    points: 2.5,
                    data: empty_object(),
                    options: vec![
                        AnswerOption { id: "c".into(), text: "2".into(), image_id: None, correct: true },
                        AnswerOption { id: "d".into(), text: "3".into(), image_id: None, correct: false },
                        AnswerOption { id: "e".into(), text: "4".into(), image_id: None, correct: true },
                    ],
                },
            ],
            variants: vec![],
            assets,
        }
    }

    #[test]
    fn roundtrip_keeps_content_and_order() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Дроби.test");
        let saved = save(&path, &sample(), 1000).unwrap();
        assert_eq!(saved.created_at, 1000);
        assert_eq!(saved.updated_at, 1000);

        let loaded = load(&path).unwrap();
        assert_eq!(loaded, saved);
        assert_eq!(loaded.questions[1].options[2].text, "4");
        assert!(!tmp_path(&path).exists());
    }

    #[test]
    fn meta_without_loading_questions() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.test");
        save(&path, &sample(), 5).unwrap();
        let m = read_meta(&path).unwrap();
        assert_eq!(
            m,
            TestMeta {
                title: "Дроби".into(),
                subject: "Математика".into(),
                grade_level: "5".into(),
                difficulty: "medium".into(),
                question_count: 2,
                variant_count: 1,
                updated_at: 5,
            }
        );
    }

    #[test]
    fn drops_unreferenced_images() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.test");
        save(&path, &sample(), 1).unwrap();
        let loaded = load(&path).unwrap();
        assert!(loaded.assets.contains_key("img1"));
        assert!(!loaded.assets.contains_key("unused"));
    }

    #[test]
    fn resave_overwrites_and_keeps_created_at() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.test");
        let first = save(&path, &sample(), 1).unwrap();
        let mut edited = first.clone();
        edited.questions.remove(0);
        save(&path, &edited, 2).unwrap();
        let loaded = load(&path).unwrap();
        assert_eq!(loaded.questions.len(), 1);
        assert_eq!(loaded.created_at, 1);
        assert_eq!(loaded.updated_at, 2);
    }

    #[test]
    fn rejects_foreign_files() {
        let dir = tempfile::tempdir().unwrap();

        let text = dir.path().join("notes.test");
        std::fs::write(&text, "просто текст").unwrap();
        assert!(load(&text).is_err());

        let other_db = dir.path().join("other.test");
        Connection::open(&other_db).unwrap().execute_batch("CREATE TABLE x (y);").unwrap();
        assert_eq!(load(&other_db).unwrap_err().0, "Это не файл теста Тестора");

        assert_eq!(load(&dir.path().join("missing.test")).unwrap_err().0, "Файл не найден");
    }

    #[test]
    fn images_inside_data_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.test");
        let mut doc = sample();
        doc.questions[0].data = serde_json::json!({ "pairs": [{ "id": "p1", "left": "", "leftImageId": "img2", "right": "x" }] });
        doc.assets.insert("img2".into(), Asset { mime: "image/png".into(), data: "AAAA".into() });
        save(&path, &doc, 1).unwrap();
        assert!(load(&path).unwrap().assets.contains_key("img2"));
    }

    #[test]
    fn variants_roundtrip_and_meta() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v.test");
        let mut doc = sample();
        let ids: Vec<String> = doc.questions.iter().map(|q| q.id.clone()).collect();
        doc.variants = vec![
            Variant { id: "a".into(), name: "Вариант 1".into(), question_ids: vec![ids[0].clone()] },
            Variant { id: "b".into(), name: "Вариант 2".into(), question_ids: vec![ids[1].clone()] },
        ];
        save(&path, &doc, 1).unwrap();
        let loaded = load(&path).unwrap();
        assert_eq!(loaded.variants, doc.variants);
        assert_eq!(loaded.variant_questions(Some("b"))[0].id, ids[1]);
        let meta = read_meta(&path).unwrap();
        assert_eq!((meta.variant_count, meta.question_count), (2, 1));
        // Файл без вариантов читается как раньше.
        let plain = dir.path().join("p.test");
        save(&plain, &sample(), 1).unwrap();
        assert!(load(&plain).unwrap().variants.is_empty());
        assert_eq!(read_meta(&plain).unwrap().variant_count, 1);
    }

    #[test]
    fn same_picture_uploaded_twice_is_one_picture() {
        let picture = |data: &str| Asset { mime: "image/png".into(), data: data.into() };
        let mut doc: TestDoc = serde_json::from_value(serde_json::json!({
            "title": "Т", "assets": {},
            "questions": [{ "id": "q", "type": "matching", "text": "?", "points": 1, "options": [], "imageId": "c",
                "data": { "pairs": [{ "id": "1", "leftImageId": "b", "rightImageId": "a" }, { "id": "2", "rightImageId": "c" }] } }]
        }))
        .unwrap();
        doc.assets = [("a", "AAAA"), ("b", "BBBB"), ("c", "AAAA")].map(|(id, data)| (id.to_string(), picture(data))).into();
        doc.unify_images();
        let q = &doc.questions[0];
        assert_eq!(q.image_id.as_deref(), Some("a"));
        assert_eq!(q.data["pairs"][0]["leftImageId"], "b");
        assert_eq!(q.data["pairs"][1]["rightImageId"], "a");
    }
}
