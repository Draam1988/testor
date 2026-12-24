//! Работы (запущенный в уроке тест), попытки учеников, ответы и проверка.
//!
//! Правильные ответы живут только здесь: на телефон уходят вопросы без них,
//! проверка — на стороне программы.

use crate::answer::Answer;
use crate::answer_check::{exact_answer_matches, parse_number, passage_gap_ids, text_answer_matches};
use crate::error::{AppError, AppResult};
use crate::journal::{new_id, Journal};
use crate::lessons::{Lesson, LessonMode, Participant};
use crate::test_file::{Asset, Question, TestDoc};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Ответы, пришедшие чуть позже дедлайна (задержка сети), ещё принимаются.
pub const DEADLINE_GRACE_MS: u64 = 3_000;

/// Когда ученик видит свой результат.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Default)]
#[serde(rename_all = "lowercase")]
pub enum ResultsPolicy {
    /// Как только работа закончится (имя осталось от прежних версий: тогда — сразу после сдачи).
    #[default]
    Immediate,
    /// После конца работы, когда учитель нажмёт «Открыть результаты».
    Manual,
    /// Не показывать.
    Never,
}

/// Пороги оценок в процентах: с какого процента ставится «3», «4», «5».
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GradeScale {
    pub three: f64,
    pub four: f64,
    pub five: f64,
}

impl Default for GradeScale {
    fn default() -> Self {
        Self { three: 50.0, four: 70.0, five: 85.0 }
    }
}

impl GradeScale {
    pub fn grade(&self, percent: f64) -> u8 {
        // 14,5 из 25 — ровно 58 %, но в двоичных дробях чуть меньше.
        let percent = percent + 1e-9;
        if percent >= self.five {
            5
        } else if percent >= self.four {
            4
        } else if percent >= self.three {
            3
        } else {
            2
        }
    }
}

/// Как раздавать варианты теста ученикам.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Default)]
#[serde(rename_all = "lowercase")]
pub enum VariantMode {
    /// Все получают первый вариант.
    #[default]
    Off,
    /// По кругу в порядке входа: 1, 2, 3, 1, 2… — соседи почти всегда получают разное.
    Circle,
    /// Случайный вариант.
    Random,
}

/// Параметры запуска работы.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct WorkSettings {
    /// Время на работу в минутах; None — без ограничения.
    pub timer_minutes: Option<u32>,
    pub shuffle_questions: bool,
    pub shuffle_options: bool,
    pub results: ResultsPolicy,
    /// Показывать ли ученику правильные ответы в разборе.
    pub show_correct: bool,
    /// Разбор с верными ответами — только когда работа закончилась. У работ прежних версий — сразу.
    pub review_after_end: bool,
    pub grade_scale: GradeScale,
    /// Запрет перевыбора: ученик нажимает «Ответить», и ответ больше не меняется.
    pub lock_answers: bool,
    /// Имя ученика узором поверх вопроса.
    pub watermark: bool,
    /// Ученик может сохранить разбор картинкой (если результат ему показан).
    pub allow_download: bool,
    /// Раздача вариантов теста (если у теста их несколько).
    pub variant_mode: VariantMode,
    /// Адрес, по которому телефон проверяет, есть ли у него интернет; None — не проверять.
    pub probe_url: Option<String>,
}

impl WorkSettings {
    /// Только HTTPS: ответ по HTTP может подменить роутер.
    pub fn probe(&self) -> Option<&str> {
        self.probe_url.as_deref().filter(|u| u.starts_with("https://"))
    }

    /// Параметры новой работы. Разбор — только после её конца, что бы ни прислало окно: иначе один ученик
    /// сдаст наугад и раздаст верные ответы остальным. `false` остаётся лишь у работ прежних версий.
    pub fn for_launch(self) -> Self {
        Self { review_after_end: true, ..self }
    }
}

impl Default for WorkSettings {
    fn default() -> Self {
        Self {
            timer_minutes: None,
            shuffle_questions: false,
            shuffle_options: false,
            results: ResultsPolicy::default(),
            show_correct: false,
            review_after_end: false,
            grade_scale: GradeScale::default(),
            lock_answers: false,
            watermark: false,
            allow_download: true,
            variant_mode: VariantMode::Off,
            probe_url: None,
        }
    }
}

/// Процент выполнения (0–100).
pub fn percent(score: f64, max: f64) -> f64 {
    if max > 0.0 {
        (score / max * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    }
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Work {
    pub id: String,
    pub lesson_id: String,
    pub title: String,
    pub settings: WorkSettings,
    pub question_count: u32,
    pub max_score: f64,
    pub started_at: u64,
    pub deadline_at: Option<u64>,
    pub ended_at: Option<u64>,
    /// Учитель открыл результаты (для политики «по кнопке»).
    pub results_released_at: Option<u64>,
    /// Кому выдана: id учеников класса или участников урока. None — всем, кто не пишет
    /// в это же время другую работу. Пустой список — тем, кто отсканирует QR-код работы.
    pub assignees: Option<Vec<String>>,
    /// Код работы в адресе: QR работы подключает сразу к ней.
    pub join_code: String,
}

/// Куда ведёт код из адреса: в урок (общий QR) или в конкретную работу (QR работы).
pub enum CodeTarget {
    Lesson,
    Work(Box<Work>),
}

impl Work {
    /// Работы шли одновременно (хотя бы какое-то время).
    fn overlaps(&self, other: &Work) -> bool {
        let ends = |w: &Work| w.ended_at.unwrap_or(u64::MAX);
        self.started_at < ends(other) && other.started_at < ends(self)
    }

    /// Работа выдана ученику явно (в списке адресатов).
    pub fn lists(&self, p: &Participant) -> bool {
        self.assignees
            .as_ref()
            .is_some_and(|list| list.iter().any(|k| *k == p.id || Some(k) == p.student_id.as_ref()))
    }

    /// Работа выдана ученику: явно или как «всем остальным» — если в то же время
    /// ему не выдана другая работа.
    pub fn covers(&self, p: &Participant, lesson_works: &[Work]) -> bool {
        match self.assignees {
            Some(_) => self.lists(p),
            None => !lesson_works.iter().any(|o| o.id != self.id && o.lists(p) && o.overlaps(self)),
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum AttemptStatus {
    InProgress,
    /// Ученик сдал сам.
    Submitted,
    /// Закрыта по таймеру или учителем — засчитаны сохранённые ответы.
    Closed,
}

impl AttemptStatus {
    fn as_str(self) -> &'static str {
        match self {
            Self::InProgress => "in_progress",
            Self::Submitted => "submitted",
            Self::Closed => "closed",
        }
    }

    pub(crate) fn parse(s: &str) -> Self {
        match s {
            "submitted" => Self::Submitted,
            "closed" => Self::Closed,
            _ => Self::InProgress,
        }
    }
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Attempt {
    pub id: String,
    pub work_id: String,
    pub participant_id: String,
    pub status: AttemptStatus,
    pub started_at: u64,
    pub submitted_at: Option<u64>,
    pub score: Option<f64>,
    /// Порядок вопросов для этого ученика (с учётом перемешивания).
    pub question_order: Vec<String>,
    /// Порядок вариантов по вопросам.
    pub option_order: HashMap<String, Vec<String>>,
    /// Вариант теста, который достался ученику (None — у теста один вариант).
    pub variant: Option<String>,
}

/// Прогресс ученика по работе — для пульта учителя.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AttemptProgress {
    pub activity: crate::activity::ActivitySummary,
    /// Уходы и обрывы связи эпизодами.
    pub watch: crate::episodes::Watch,
    pub participant_id: String,
    pub status: AttemptStatus,
    pub answered: u32,
    /// Сколько данных ответов верны на сейчас — автопроверкой, без развёрнутых.
    pub correct: u32,
    /// Сколько данных ответов проверяются автоматически — знаменатель процента верных.
    pub checkable: u32,
    pub score: Option<f64>,
    /// Оценка по шкале работы — когда работа проверена.
    pub grade: Option<u8>,
    /// Есть развёрнутые ответы, которые учитель ещё не оценил.
    pub pending_review: bool,
    /// Вопросы, ответ на которые пришёл после конца работы и в балл не вошёл.
    pub late_answers: u32,
    /// Максимальный балл варианта этого ученика.
    pub max_score: f64,
    /// Название варианта теста; None — у теста один вариант.
    pub variant: Option<String>,
}

const WORK_COLUMNS: &str = "id, lesson_id, title, settings, question_count, max_score, started_at, deadline_at, \
     ended_at, results_released_at, assignees, join_code";

fn work_from_row(r: &Row) -> rusqlite::Result<Work> {
    let settings: String = r.get(3)?;
    Ok(Work {
        id: r.get(0)?,
        lesson_id: r.get(1)?,
        title: r.get(2)?,
        settings: serde_json::from_str(&settings).unwrap_or_default(),
        question_count: r.get(4)?,
        max_score: r.get(5)?,
        started_at: r.get::<_, i64>(6)? as u64,
        deadline_at: r.get::<_, Option<i64>>(7)?.map(|v| v as u64),
        ended_at: r.get::<_, Option<i64>>(8)?.map(|v| v as u64),
        results_released_at: r.get::<_, Option<i64>>(9)?.map(|v| v as u64),
        assignees: r.get::<_, Option<String>>(10)?.and_then(|s| serde_json::from_str(&s).ok()),
        join_code: r.get(11)?,
    })
}

const ATTEMPT_COLUMNS: &str =
    "id, work_id, participant_id, status, started_at, submitted_at, score, question_order, option_order, variant";

fn attempt_from_row(r: &Row) -> rusqlite::Result<Attempt> {
    let q: String = r.get(7)?;
    let o: String = r.get(8)?;
    Ok(Attempt {
        id: r.get(0)?,
        work_id: r.get(1)?,
        participant_id: r.get(2)?,
        status: AttemptStatus::parse(&r.get::<_, String>(3)?),
        started_at: r.get::<_, i64>(4)? as u64,
        submitted_at: r.get::<_, Option<i64>>(5)?.map(|v| v as u64),
        score: r.get(6)?,
        question_order: serde_json::from_str(&q).unwrap_or_default(),
        option_order: serde_json::from_str(&o).unwrap_or_default(),
        variant: r.get(9)?,
    })
}

/// Тест можно запускать: у каждого вопроса есть текст, ≥2 вариантов и правильный ответ.
pub fn validate_test(doc: &TestDoc) -> AppResult<()> {
    if doc.questions.is_empty() {
        return Err(AppError::new("В тесте нет вопросов"));
    }
    if doc.variants.is_empty() {
        for (i, q) in doc.questions.iter().enumerate() {
            if let Some(p) = question_problem(q) {
                return Err(AppError::new(format!("Вопрос {}: {p}. Исправьте тест в конструкторе.", i + 1)));
            }
        }
        return Ok(());
    }
    for v in &doc.variants {
        let questions = doc.variant_questions(Some(&v.id));
        if questions.is_empty() {
            return Err(AppError::new(format!("В варианте «{}» нет вопросов. Исправьте тест в конструкторе.", v.name)));
        }
        for (i, q) in questions.iter().enumerate() {
            if let Some(p) = question_problem(q) {
                return Err(AppError::new(format!("{}, вопрос {}: {p}. Исправьте тест в конструкторе.", v.name, i + 1)));
            }
        }
    }
    Ok(())
}

/// Сумма баллов вариантов: наибольшая — «максимум» работы для пульта и журнала.
pub fn variants_max_score(doc: &TestDoc) -> f64 {
    variant_ids(doc).iter().map(|v| attempt_max(doc, v.as_deref())).fold(0.0, f64::max)
}

/// Id вариантов теста; у теста без вариантов — один `None`.
pub fn variant_ids(doc: &TestDoc) -> Vec<Option<String>> {
    if doc.variants.is_empty() {
        vec![None]
    } else {
        doc.variants.iter().map(|v| Some(v.id.clone())).collect()
    }
}

/// Максимальный балл варианта.
pub fn attempt_max(doc: &TestDoc, variant: Option<&str>) -> f64 {
    doc.variant_questions(variant).iter().map(|q| q.points).sum()
}

/// Типы вопросов, которые знает эта версия программы.
pub const QUESTION_KINDS: &[&str] = &["single", "multiple", "truefalse", "short", "matching", "ordering", "cloze", "essay"];

/// Самый длинный текстовый ответ (символов).
const MAX_TEXT_ANSWER: usize = 200;

/// Включено только настоящим `true`, как в `shortData` на стороне TypeScript: посторонний тип
/// не должен отбросить остальные настройки вопроса.
fn only_true<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(serde_json::Value::deserialize(d)? == serde_json::Value::Bool(true))
}

/// Настройки краткого ответа (`data` вопроса типа "short").
#[derive(Deserialize, Default, Debug, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct ShortData {
    /// Верные записи ответа: «0,5», «1/2», «половина».
    pub answers: Vec<String>,
    /// Ответ обязан быть числом.
    #[serde(deserialize_with = "only_true")]
    pub numeric: bool,
    /// Допуск для числа: |ответ − верный| ≤ tolerance.
    pub tolerance: Option<f64>,
    /// Только точная запись: 0,5 — не 1/2. Числовой режим и допуск не действуют.
    #[serde(deserialize_with = "only_true")]
    pub exact: bool,
}

impl ShortData {
    pub fn of(q: &Question) -> Self {
        serde_json::from_value(q.data.clone()).unwrap_or_default()
    }
}

/// Настройки «развёрнутого ответа».
#[derive(Deserialize, Default, Debug, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct EssayData {
    pub max_length: Option<u32>,
}

impl EssayData {
    /// Самая длинная допустимая запись: по умолчанию 2000 знаков, не больше 5000.
    pub fn limit(q: &Question) -> usize {
        let d: Self = serde_json::from_value(q.data.clone()).unwrap_or_default();
        d.max_length.unwrap_or(2000).clamp(1, 5000) as usize
    }
}

/// Оценка учителя за развёрнутый ответ.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    pub score: f64,
    pub comment: Option<String>,
    pub reviewed_at: u64,
}

/// Вопросы, которые проверяет учитель.
pub fn essay_ids(doc: &TestDoc) -> Vec<String> {
    doc.questions.iter().filter(|q| q.kind == "essay").map(|q| q.id.clone()).collect()
}

/// Элемент с текстом и картинкой (пары, лишние, элементы порядка).
#[derive(Deserialize, Serialize, Default, Debug, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct Item {
    pub id: String,
    pub text: String,
    pub image_id: Option<String>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct Pair {
    pub id: String,
    pub left: String,
    pub left_image_id: Option<String>,
    pub right: String,
    pub right_image_id: Option<String>,
}

/// Настройки «соответствия» (`data` вопроса).
#[derive(Deserialize, Default, Debug, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct MatchingData {
    pub pairs: Vec<Pair>,
    pub extras: Vec<Item>,
}

impl MatchingData {
    pub fn of(q: &Question) -> Self {
        serde_json::from_value(q.data.clone()).unwrap_or_default()
    }
    /// Левые — в порядке учителя.
    pub fn lefts(&self) -> Vec<Item> {
        self.pairs
            .iter()
            .map(|p| Item { id: p.id.clone(), text: p.left.clone(), image_id: p.left_image_id.clone() })
            .collect()
    }
    /// Правые: ответы пар (id пары) и лишние.
    pub fn rights(&self) -> Vec<Item> {
        self.pairs
            .iter()
            .map(|p| Item { id: p.id.clone(), text: p.right.clone(), image_id: p.right_image_id.clone() })
            .chain(self.extras.iter().cloned())
            .collect()
    }
}

/// Настройки «порядка»: элементы в правильном порядке.
#[derive(Deserialize, Default, Debug, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct OrderingData {
    pub items: Vec<Item>,
}

impl OrderingData {
    pub fn of(q: &Question) -> Self {
        serde_json::from_value(q.data.clone()).unwrap_or_default()
    }
}

/// Пропуск в тексте: ввод с верными записями или выбор из списка.
#[derive(Deserialize, Default, Debug, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct Gap {
    pub id: String,
    /// "input" | "select"
    pub kind: String,
    pub answers: Vec<String>,
    pub options: Vec<Item>,
    pub correct: Option<String>,
}

/// Настройки «пропусков в тексте»: `passage` с метками `{{id}}` и настройки каждого пропуска.
#[derive(Deserialize, Default, Debug, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct ClozeData {
    pub passage: String,
    pub gaps: Vec<Gap>,
}

impl ClozeData {
    pub fn of(q: &Question) -> Self {
        serde_json::from_value(q.data.clone()).unwrap_or_default()
    }
    pub fn gap(&self, id: &str) -> Option<&Gap> {
        self.gaps.iter().find(|g| g.id == id)
    }
    /// Пропуски в порядке появления в тексте.
    pub fn ordered(&self) -> Vec<&Gap> {
        passage_gap_ids(&self.passage).iter().filter_map(|id| self.gap(id)).collect()
    }
}

/// Верен ли ответ в пропуске.
pub fn gap_is_right(g: &Gap, value: &str) -> bool {
    if g.kind == "select" {
        !value.is_empty() && g.correct.as_deref() == Some(value)
    } else {
        text_answer_matches(value, &g.answers, false, None)
    }
}

/// Как элемент выглядит для ученика: одинаковые на вид элементы взаимозаменяемы.
fn looks_like(i: &Item) -> (String, Option<String>) {
    let text = crate::answer_check::visible_text(&i.text);
    (text.split_whitespace().collect::<Vec<_>>().join(" "), i.image_id.clone())
}

/// Какие пары «соответствия» составлены верно: id пары → верно ли. Сравнивается содержимое,
/// а не id: «2 — чётное» и «4 — чётное» — ученик не может знать, какое «чётное» чьё.
pub fn matching_results(d: &MatchingData, answer: &Answer) -> BTreeMap<String, bool> {
    matching_outcome(d, answer).0
}

/// То же и верная правая часть для каждой пары. У одинаковых левых это та, что ещё не названа.
pub fn matching_outcome(d: &MatchingData, answer: &Answer) -> (BTreeMap<String, bool>, BTreeMap<String, String>) {
    let given = |id: &str| if let Answer::Map(m) = answer { m.get(id) } else { None };
    let rights = d.rights();
    let left_of = |p: &Pair| looks_like(&Item { id: String::new(), text: p.left.clone(), image_id: p.left_image_id.clone() });
    let right_of = |id: &str| rights.iter().find(|i| i.id == id).map(looks_like);
    // Верные правые части для каждой левой; у одинаковых левых они общие.
    let mut expected: Vec<_> = d.pairs.iter().map(|p| (left_of(p), p.id.as_str())).collect();
    let mut key = BTreeMap::new();
    for p in &d.pairs {
        let Some(chosen) = given(&p.id) else { continue };
        let look = right_of(chosen);
        if let Some(i) = expected.iter().position(|(l, id)| look.is_some() && *l == left_of(p) && right_of(id) == look) {
            expected.remove(i);
            key.insert(p.id.clone(), chosen.clone());
        }
    }
    let results = d.pairs.iter().map(|p| (p.id.clone(), key.contains_key(&p.id))).collect();
    for p in &d.pairs {
        if !key.contains_key(&p.id) {
            if let Some(i) = expected.iter().position(|(l, _)| *l == left_of(p)) {
                key.insert(p.id.clone(), expected.remove(i).1.to_string());
            }
        }
    }
    (results, key)
}

/// Ключ порядка вариантов пропуска с выбором в `option_order` попытки.
pub fn gap_order_key(question_id: &str, gap_id: &str) -> String {
    format!("{question_id}/{gap_id}")
}

/// Элементы в порядке, который видит ученик.
pub fn arrange(items: Vec<Item>, order: Option<&Vec<String>>) -> Vec<Item> {
    match order {
        Some(ids) => ids.iter().filter_map(|id| items.iter().find(|i| &i.id == id).cloned()).collect(),
        None => items,
    }
}

/// Что телефону можно знать о настройках вопроса (без правильных ответов).
/// `order` — порядок правых / элементов из попытки ученика.
pub fn public_data(q: &Question, orders: &HashMap<String, Vec<String>>) -> serde_json::Value {
    let order = orders.get(&q.id);
    match q.kind.as_str() {
        "cloze" => {
            let d = ClozeData::of(q);
            let gaps: Vec<serde_json::Value> = d
                .gaps
                .iter()
                .map(|g| {
                    let options = arrange(g.options.clone(), orders.get(&gap_order_key(&q.id, &g.id)));
                    serde_json::json!({ "id": g.id, "kind": g.kind, "options": options })
                })
                .collect();
            serde_json::json!({ "passage": d.passage, "gaps": gaps })
        }
        "essay" => serde_json::json!({ "maxLength": EssayData::limit(q) }),
        "short" => {
            let d = ShortData::of(q);
            serde_json::json!({ "numeric": d.numeric && !d.exact })
        }
        "matching" => {
            let d = MatchingData::of(q);
            serde_json::json!({ "left": d.lefts(), "right": arrange(d.rights(), order) })
        }
        "ordering" => serde_json::json!({ "items": arrange(OrderingData::of(q).items, order) }),
        _ => serde_json::json!({}),
    }
}

/// Порядок, в котором ученик видит варианты / правые / элементы.
fn shown_order(q: &Question, shuffle_options: bool) -> Vec<String> {
    match q.kind.as_str() {
        // Правые и элементы перемешиваются всегда: иначе ответ виден по расположению.
        "matching" => {
            let mut ids: Vec<String> = MatchingData::of(q).rights().into_iter().map(|i| i.id).collect();
            fastrand::shuffle(&mut ids);
            ids
        }
        "ordering" => {
            let items = OrderingData::of(q).items;
            let mut shown = items.clone();
            // Перемешать так, чтобы порядок не совпал с правильным на вид.
            for _ in 0..10 {
                fastrand::shuffle(&mut shown);
                if !shown.iter().map(looks_like).eq(items.iter().map(looks_like)) {
                    break;
                }
            }
            shown.into_iter().map(|i| i.id).collect()
        }
        _ => {
            let mut ids: Vec<String> = q.options.iter().map(|o| o.id.clone()).collect();
            if shuffle_options {
                fastrand::shuffle(&mut ids);
            }
            ids
        }
    }
}

fn question_problem(q: &Question) -> Option<&'static str> {
    if !QUESTION_KINDS.contains(&q.kind.as_str()) {
        return Some("неизвестный тип вопроса — обновите Тестор");
    }
    // У «пропусков» вопрос — текст с пропусками, задание может быть пустым.
    if q.kind != "cloze" && q.text.trim().is_empty() && q.image_id.is_none() {
        return Some("нет текста вопроса");
    }
    let problem = match q.kind.as_str() {
        "cloze" => cloze_problem(&ClozeData::of(q)),
        "essay" => None,
        "short" => short_problem(&ShortData::of(q)),
        "matching" => matching_problem(&MatchingData::of(q)),
        "ordering" => ordering_problem(&OrderingData::of(q)),
        _ => choice_problem(q),
    };
    if problem.is_some() {
        problem
    } else if q.points <= 0.0 || !q.points.is_finite() {
        Some("баллы должны быть больше нуля")
    } else {
        None
    }
}

fn cloze_problem(d: &ClozeData) -> Option<&'static str> {
    let ids = passage_gap_ids(&d.passage);
    if ids.is_empty() {
        return Some("нет ни одного пропуска");
    }
    for id in &ids {
        let Some(g) = d.gap(id) else {
            return Some("пропуск без ответа");
        };
        if g.kind == "select" {
            if g.options.len() < 2 {
                return Some("у пропуска с выбором нужно минимум 2 варианта");
            }
            if g.options.iter().any(|o| blank(&o.text, &o.image_id)) {
                return Some("есть пустой вариант пропуска");
            }
            if !g.correct.as_ref().is_some_and(|c| g.options.iter().any(|o| &o.id == c)) {
                return Some("у пропуска не отмечен верный вариант");
            }
        } else if !g.answers.iter().any(|a| !a.trim().is_empty()) {
            return Some("у пропуска не указан верный ответ");
        }
    }
    None
}

fn blank(text: &str, image: &Option<String>) -> bool {
    text.trim().is_empty() && image.is_none()
}

fn matching_problem(d: &MatchingData) -> Option<&'static str> {
    if d.pairs.len() < 2 {
        Some("нужно минимум 2 пары")
    } else if d.pairs.iter().any(|p| blank(&p.left, &p.left_image_id) || blank(&p.right, &p.right_image_id)) {
        Some("есть пустая сторона пары")
    } else if d.extras.iter().any(|x| blank(&x.text, &x.image_id)) {
        Some("есть пустой лишний вариант")
    } else {
        None
    }
}

fn ordering_problem(d: &OrderingData) -> Option<&'static str> {
    if d.items.len() < 2 {
        Some("нужно минимум 2 элемента")
    } else if d.items.iter().any(|i| blank(&i.text, &i.image_id)) {
        Some("есть пустой элемент")
    } else {
        None
    }
}

fn short_problem(d: &ShortData) -> Option<&'static str> {
    let filled: Vec<&String> = d.answers.iter().filter(|a| !a.trim().is_empty()).collect();
    if filled.is_empty() {
        Some("не указан верный ответ")
    } else if d.numeric && !d.exact && filled.iter().any(|a| parse_number(a).is_none()) {
        Some("числовой ответ записан не числом")
    } else {
        None
    }
}

/// Вопросы с вариантами: один ответ, несколько ответов, верно / неверно.
fn choice_problem(q: &Question) -> Option<&'static str> {
    let correct = q.options.iter().filter(|o| o.correct).count();
    if q.kind == "truefalse" && q.options.len() != 2 {
        Some("у «верно / неверно» должно быть ровно два варианта")
    } else if q.options.len() < 2 {
        Some("нужно минимум 2 варианта ответа")
    } else if q.options.iter().any(|o| o.text.trim().is_empty() && o.image_id.is_none()) {
        Some("есть пустой вариант ответа")
    } else if correct == 0 {
        Some("не отмечен правильный ответ")
    } else if q.kind == "truefalse" && correct > 1 {
        Some("отметьте один правильный вариант")
    } else if q.kind == "single" && correct > 1 {
        Some("отмечено несколько правильных, а тип — «один ответ»")
    } else {
        None
    }
}

/// Баллы за вопрос: всё или ничего.
pub fn grade_question(q: &Question, answer: &Answer) -> f64 {
    let right = match q.kind.as_str() {
        "short" => {
            let d = ShortData::of(q);
            if d.exact {
                exact_answer_matches(answer.text(), &d.answers)
            } else {
                text_answer_matches(answer.text(), &d.answers, d.numeric, d.tolerance)
            }
        }
        "matching" => {
            let results = matching_results(&MatchingData::of(q), answer);
            !results.is_empty() && results.values().all(|right| *right)
        }
        "ordering" => {
            let d = OrderingData::of(q);
            let given: Option<Vec<_>> =
                answer.choice().iter().map(|id| d.items.iter().find(|i| &i.id == id).map(looks_like)).collect();
            given == Some(d.items.iter().map(looks_like).collect())
        }
        // Развёрнутый ответ проверяет учитель: автоматически — ноль.
        "essay" => false,
        "cloze" => {
            let d = ClozeData::of(q);
            let ids = passage_gap_ids(&d.passage);
            match answer {
                Answer::Map(m) if !ids.is_empty() => ids.iter().all(|id| {
                    let (Some(g), Some(v)) = (d.gap(id), m.get(id)) else {
                        return false;
                    };
                    gap_is_right(g, v)
                }),
                _ => false,
            }
        }
        _ => {
            // Выбор: выбранные варианты точно совпадают с правильными.
            let correct: HashSet<&str> = q.options.iter().filter(|o| o.correct).map(|o| o.id.as_str()).collect();
            let chosen: HashSet<&str> = answer.choice().iter().map(String::as_str).collect();
            !chosen.is_empty() && chosen == correct
        }
    };
    if right {
        q.points
    } else {
        0.0
    }
}

#[cfg(test)]
pub fn grade(doc: &TestDoc, answers: &HashMap<String, Answer>) -> f64 {
    crate::scores::check_all(doc, answers).values().map(|c| c.earned).sum()
}

/// Форма ответа соответствует типу вопроса и вариантам.
pub(crate) fn check_answer(q: &Question, answer: &Answer) -> AppResult<()> {
    match (q.kind.as_str(), answer) {
        ("short", Answer::Text(t)) if t.chars().count() > MAX_TEXT_ANSWER => Err(AppError::new("Слишком длинный ответ")),
        ("short", Answer::Text(_)) => Ok(()),
        ("single" | "multiple" | "truefalse", Answer::Choice(ids)) => {
            let unique: HashSet<&String> = ids.iter().collect();
            if unique.len() != ids.len() || !ids.iter().all(|id| q.options.iter().any(|o| &o.id == id)) {
                return Err(AppError::new("Нет такого варианта ответа"));
            }
            if q.kind != "multiple" && ids.len() > 1 {
                return Err(AppError::new("В этом вопросе можно выбрать только один ответ"));
            }
            Ok(())
        }
        ("matching", Answer::Map(m)) => {
            let d = MatchingData::of(q);
            let rights: HashSet<String> = d.rights().into_iter().map(|i| i.id).collect();
            let mut used = HashSet::new();
            for (left, right) in m {
                if !d.pairs.iter().any(|p| &p.id == left) {
                    return Err(AppError::new("Нет такого варианта ответа"));
                }
                if right.is_empty() {
                    continue; // пара ещё не выбрана
                }
                if !rights.contains(right) {
                    return Err(AppError::new("Нет такого варианта ответа"));
                }
                if !used.insert(right) {
                    return Err(AppError::new("Этот вариант уже выбран для другой строки"));
                }
            }
            Ok(())
        }
        ("essay", Answer::Text(t)) if t.chars().count() > EssayData::limit(q) => Err(AppError::new("Слишком длинный ответ")),
        ("essay", Answer::Text(_)) => Ok(()),
        ("cloze", Answer::Map(m)) => {
            let d = ClozeData::of(q);
            let ids = passage_gap_ids(&d.passage);
            for (gap_id, v) in m {
                if !ids.contains(gap_id) {
                    return Err(AppError::new("Нет такого пропуска"));
                }
                let Some(g) = d.gap(gap_id) else {
                    return Err(AppError::new("Нет такого пропуска"));
                };
                if g.kind == "select" {
                    if !v.is_empty() && !g.options.iter().any(|o| &o.id == v) {
                        return Err(AppError::new("Нет такого варианта ответа"));
                    }
                } else if v.chars().count() > 100 {
                    return Err(AppError::new("Слишком длинный ответ"));
                }
            }
            Ok(())
        }
        ("ordering", Answer::Choice(ids)) => {
            let mut a: Vec<&String> = ids.iter().collect();
            let mut b: Vec<String> = OrderingData::of(q).items.into_iter().map(|i| i.id).collect();
            a.sort();
            b.sort();
            if a.into_iter().eq(b.iter()) {
                Ok(())
            } else {
                Err(AppError::new("Нужно расставить все элементы"))
            }
        }
        _ => Err(AppError::new("Ответ не подходит к этому вопросу")),
    }
}

/// Новый урок вместе с запуском работы («Раздать»).
#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct NewLesson {
    pub mode: LessonMode,
    pub class_id: Option<String>,
    pub room_code_id: Option<String>,
    /// Идущий урок, который учитель решил завершить ради нового; None — урок не шёл.
    pub instead_of: Option<String>,
}

/// Что изменилось при запуске: об этом узнают телефоны.
pub struct Launched {
    pub work: Work,
    pub lesson_ended: bool,
    pub lesson_started: bool,
}

/// Какая из работ урока — работа ученика; `attempts` — состояния начатых им.
pub(crate) fn pick_work<'a>(works: &'a [Work], attempts: &HashMap<String, AttemptStatus>, p: &Participant) -> Option<&'a Work> {
    let running = || works.iter().filter(|w| w.ended_at.is_none());
    running()
        .find(|w| attempts.get(&w.id) == Some(&AttemptStatus::InProgress))
        .or_else(|| running().find(|w| w.lists(p)))
        .or_else(|| running().find(|w| w.covers(p, works)))
        .or_else(|| works.iter().rev().find(|w| attempts.contains_key(&w.id)))
}

impl Journal {
    /// Запуск работы: в идущем уроке, в новом или в новом вместо идущего. Всё одной операцией:
    /// не запустилась работа — прежний урок идёт как шёл, а пустого нового не остаётся.
    pub fn launch_work(
        &self,
        doc: &TestDoc,
        source_path: Option<&str>,
        settings: &WorkSettings,
        assignees: Option<&[String]>,
        new_lesson: Option<&NewLesson>,
        now: u64,
    ) -> AppResult<Launched> {
        self.atomic(|| {
            let current = self.active_lesson()?;
            let (lesson, lesson_ended, lesson_started) = match (current, new_lesson) {
                (None, None) => return Err(AppError::new("Урок не идёт — начните урок")),
                (Some(lesson), None) => (lesson, false, false),
                // Участников у нового урока ещё нет: список из прежнего к нему не относится.
                (_, Some(_)) if assignees.is_some_and(|a| !a.is_empty()) => {
                    return Err(AppError::new("В новом уроке работу можно выдать только всем"));
                }
                (current, Some(n)) => {
                    let ended = current.is_some();
                    if let Some(lesson) = current {
                        // Завершается только тот урок, который учитель видел в окне запуска.
                        if n.instead_of.as_ref() != Some(&lesson.id) {
                            return Err(AppError::new("Урок уже идёт. Откройте запуск ещё раз: можно раздать работу в нём или начать новый"));
                        }
                        self.end_lesson(&lesson.id, now)?;
                    }
                    (self.start_lesson(n.mode, n.class_id.as_deref(), n.room_code_id.as_deref(), now)?, ended, true)
                }
            };
            let work = self.start_work(&lesson.id, doc, source_path, settings, assignees, now)?;
            Ok(Launched { work, lesson_ended, lesson_started })
        })
    }

    pub fn start_work(
        &self,
        lesson_id: &str,
        doc: &TestDoc,
        source_path: Option<&str>,
        settings: &WorkSettings,
        assignees: Option<&[String]>,
        now: u64,
    ) -> AppResult<Work> {
        self.atomic(|| {
            let lesson_active = self.active_lesson()?.is_some_and(|l| l.id == lesson_id);
            if !lesson_active {
                return Err(AppError::new("Урок не идёт — начните урок"));
            }
            let running = self.running_works(lesson_id)?;
            match assignees {
                None => {
                    if running.iter().any(|w| w.assignees.is_none()) {
                        return Err(AppError::new(
                            "Работа для всех уже идёт — новую можно выдать только отмеченным ученикам",
                        ));
                    }
                }
                Some(list) => {
                    // Ученик пишет одну работу за раз: занят, если работа выдана ему явно
                    // или он уже начал работу «для всех».
                    let participants = self.participants(lesson_id)?;
                    let key_of = |k: &String| participants.iter().find(|p| p.id == *k || p.student_id.as_ref() == Some(k));
                    for k in list {
                        let p = key_of(k);
                        for w in &running {
                            let busy = match (&w.assignees, p) {
                                (Some(l), _) => l.contains(k) || p.is_some_and(|p| w.lists(p)),
                                (None, Some(p)) => self.attempt(&w.id, &p.id)?.is_some(),
                                (None, None) => false,
                            };
                            if busy {
                                let name = p.map(|p| p.name.clone()).or(self.student_name(k)?).unwrap_or_default();
                                return Err(AppError::new(format!("{name} уже пишет «{}»", w.title)));
                            }
                        }
                    }
                }
            }
            validate_test(doc)?;
            if settings.timer_minutes == Some(0) {
                return Err(AppError::new("Время на работу должно быть больше нуля"));
            }

            // Картинки — отдельно, по одной на содержимое: иначе журнал рос бы на весь тест с каждым запуском.
            let mut stored = doc.clone();
            stored.unify_images();
            let images = std::mem::take(&mut stored.assets);

            let id = new_id();
            let title = if doc.title.trim().is_empty() { "Без названия".to_string() } else { doc.title.trim().to_string() };
            let max_score = variants_max_score(doc);
            let deadline = settings.timer_minutes.map(|m| now + u64::from(m) * 60_000);
            let join_code = self.fresh_code(lesson_id)?;
            self.conn().execute(
                "INSERT INTO works (id, lesson_id, title, source_path, test_snapshot, settings,
                                    question_count, max_score, started_at, deadline_at, assignees, join_code, qr_open)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                params![
                    id,
                    lesson_id,
                    title,
                    source_path,
                    serde_json::to_string(&stored)?,
                    serde_json::to_string(settings)?,
                    variant_ids(doc).iter().map(|v| doc.variant_questions(v.as_deref()).len()).max().unwrap_or(0) as i64,
                    max_score,
                    now as i64,
                    deadline.map(|d| d as i64),
                    assignees.map(serde_json::to_string).transpose()?,
                    join_code,
                    assignees.is_none_or(|list| list.is_empty()),
                ],
            )?;
            for (image_id, image) in &images {
                let hash = Sha256::new().chain_update(&image.mime).chain_update([0]).chain_update(&image.data).finalize().to_vec();
                self.conn().execute(
                    "INSERT OR IGNORE INTO images (hash, mime, data) VALUES (?1, ?2, ?3)",
                    params![hash, image.mime, image.data],
                )?;
                self.conn().execute(
                    "INSERT INTO work_images (work_id, image_id, hash) VALUES (?1, ?2, ?3)",
                    params![id, image_id, hash],
                )?;
            }
            self.work(&id)?.ok_or_else(|| AppError::new("Не удалось запустить работу"))
        })
    }

    pub fn work(&self, id: &str) -> AppResult<Option<Work>> {
        Ok(self
            .conn()
            .query_row(&format!("SELECT {WORK_COLUMNS} FROM works WHERE id = ?1"), params![id], work_from_row)
            .optional()?)
    }

    fn student_name(&self, student_id: &str) -> AppResult<Option<String>> {
        Ok(self
            .conn()
            .query_row("SELECT name FROM students WHERE id = ?1", params![student_id], |r| r.get(0))
            .optional()?)
    }

    /// Новый код, не совпадающий с кодами урока и его идущих работ.
    fn fresh_code(&self, lesson_id: &str) -> AppResult<String> {
        let lesson_code = self.active_lesson()?.map(|l| l.join_code).unwrap_or_default();
        let used: Vec<String> = self.running_works(lesson_id)?.into_iter().map(|w| w.join_code).collect();
        loop {
            let code = crate::lessons::new_join_code();
            if code != lesson_code && !used.contains(&code) {
                return Ok(code);
            }
        }
    }

    /// «Новый QR» урока: подключённые остаются, старый QR больше не пускает.
    pub fn new_lesson_code(&self) -> AppResult<String> {
        self.atomic(|| {
            let lesson = self.active_lesson()?.ok_or_else(|| AppError::new("Урок не идёт"))?;
            let code = self.fresh_code(&lesson.id)?;
            self.set_join_code(&lesson.id, &code)?;
            Ok(code)
        })
    }

    /// «Новый QR» работы: старый QR работы больше не пускает.
    pub fn new_work_code(&self, work_id: &str) -> AppResult<String> {
        self.atomic(|| {
            let work = self.work(work_id)?.ok_or_else(|| AppError::new("Работа не найдена"))?;
            let code = self.fresh_code(&work.lesson_id)?;
            self.conn().execute("UPDATE works SET join_code = ?2 WHERE id = ?1", params![work_id, code])?;
            Ok(code)
        })
    }

    /// Куда пускает код из адреса. None — код устарел или чужой.
    pub fn code_target(&self, lesson: &Lesson, code: Option<&str>) -> AppResult<Option<CodeTarget>> {
        if crate::lessons::code_matches(lesson, code) {
            return Ok(Some(CodeTarget::Lesson));
        }
        let Some(code) = code.map(str::trim) else { return Ok(None) };
        Ok(self
            .running_works(&lesson.id)?
            .into_iter()
            .find(|w| !w.join_code.is_empty() && w.join_code.eq_ignore_ascii_case(code))
            .map(|w| CodeTarget::Work(Box::new(w))))
    }

    /// Может ли ученик класса подключиться по QR этой работы: он в её списке, а если
    /// список не задан — ему не выдана другая идущая работа.
    pub fn work_open_to(&self, work: &Work, student_id: &str) -> AppResult<bool> {
        let qr_open: bool = self.conn().query_row("SELECT qr_open FROM works WHERE id = ?1", [&work.id], |r| r.get(0))?;
        if !qr_open {
            return Ok(work.assignees.as_ref().is_some_and(|list| list.iter().any(|k| k == student_id)));
        }
        let elsewhere = self
            .running_works(&work.lesson_id)?
            .iter()
            .any(|o| o.id != work.id && o.assignees.as_ref().is_some_and(|l| l.iter().any(|k| k == student_id)));
        Ok(!elsewhere)
    }

    /// Уже подписанный ученик пришёл по QR работы: она выдаётся ему по тем же правилам, что и новому.
    /// Пишут одну работу за раз: пока идёт начатая — даже если ученик её сдал — вторую он не получит,
    /// иначе сдал бы пустую, увидел результат и писал заново. false — ничего не изменилось.
    pub fn enter_work_by_code(&self, token: &str, code: &str) -> AppResult<bool> {
        self.atomic(|| {
            let Some(p) = self.participant_by_token(token)? else { return Ok(false) };
            let Some(lesson) = self.active_lesson()?.filter(|l| l.id == p.lesson_id) else { return Ok(false) };
            let Some(CodeTarget::Work(work)) = self.code_target(&lesson, Some(code))? else { return Ok(false) };
            if work.assignees.is_none() || work.lists(&p) {
                return Ok(false);
            }
            let busy: bool = self.conn().query_row(
                "SELECT EXISTS (SELECT 1 FROM attempts a JOIN works w ON w.id = a.work_id
                                WHERE a.participant_id = ?1 AND a.discarded = 0 AND w.ended_at IS NULL)",
                [&p.id],
                |r| r.get(0),
            )?;
            let key = p.student_id.as_deref().unwrap_or(&p.id);
            if busy || !self.work_open_to(&work, key)? {
                return Ok(false);
            }
            self.assign_to_work(&work, key)?;
            Ok(true)
        })
    }

    /// Ученик подключился по QR работы — работа теперь выдана и ему.
    pub fn assign_to_work(&self, work: &Work, key: &str) -> AppResult<()> {
        self.atomic(|| {
            // Список читается заново: пока ученик подписывался, в работу мог войти другой.
            let Some(mut list) = self.work(&work.id)?.and_then(|w| w.assignees) else { return Ok(()) };
            if !list.iter().any(|k| k == key) {
                list.push(key.to_string());
                self.conn().execute(
                    "UPDATE works SET assignees = ?2 WHERE id = ?1",
                    params![work.id, serde_json::to_string(&list)?],
                )?;
            }
            Ok(())
        })
    }

    /// Идущие работы урока (по порядку запуска).
    pub fn running_works(&self, lesson_id: &str) -> AppResult<Vec<Work>> {
        Ok(self.lesson_works(lesson_id)?.into_iter().filter(|w| w.ended_at.is_none()).collect())
    }

    /// Идущие работы идущего урока.
    pub fn active_works(&self) -> AppResult<Vec<Work>> {
        match self.active_lesson()? {
            Some(lesson) => self.running_works(&lesson.id),
            None => Ok(Vec::new()),
        }
    }

    /// Работа ученика: идущая, выданная ему (начатая — в первую очередь), иначе последняя,
    /// которую он писал. Второе значение — работа идёт.
    pub fn work_for(&self, p: &Participant) -> AppResult<Option<(Work, bool)>> {
        let works = self.lesson_works(&p.lesson_id)?;
        let attempts: HashMap<String, AttemptStatus> = self
            .conn()
            .prepare("SELECT work_id, status FROM attempts WHERE participant_id = ?1")?
            .query_map(params![p.id], |r| Ok((r.get::<_, String>(0)?, AttemptStatus::parse(&r.get::<_, String>(1)?))))?
            .collect::<Result<_, _>>()?;
        Ok(pick_work(&works, &attempts, p).map(|w| (w.clone(), w.ended_at.is_none())))
    }

    /// Начатые работы всех участников урока: участник → работа → состояние попытки.
    pub fn started_works(&self, lesson_id: &str) -> AppResult<HashMap<String, HashMap<String, AttemptStatus>>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT a.participant_id, a.work_id, a.status FROM attempts a JOIN works w ON w.id = a.work_id WHERE w.lesson_id = ?1",
        )?;
        let rows = stmt.query_map(params![lesson_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?;
        let mut out: HashMap<String, HashMap<String, AttemptStatus>> = HashMap::new();
        for row in rows {
            let (participant, work, status) = row?;
            out.entry(participant).or_default().insert(work, AttemptStatus::parse(&status));
        }
        Ok(out)
    }

    /// Работы, которые сейчас на пульте: последняя «пачка» шедших одновременно
    /// (новая пачка начинается работой, запущенной, когда все прежние уже закончились).
    pub fn current_batch(&self, lesson_id: &str) -> AppResult<Vec<Work>> {
        let works = self.lesson_works(lesson_id)?;
        let mut start = 0;
        let mut ends = 0u64;
        for (i, w) in works.iter().enumerate() {
            if i > 0 && w.started_at >= ends {
                start = i;
            }
            ends = ends.max(w.ended_at.unwrap_or(u64::MAX));
        }
        Ok(works.into_iter().skip(start).collect())
    }

    /// Картинка из копии теста.
    pub fn work_image(&self, work_id: &str, image_id: &str) -> AppResult<Option<Asset>> {
        let image = self
            .conn()
            .query_row(
                "SELECT i.mime, i.data FROM work_images w JOIN images i ON i.hash = w.hash WHERE w.work_id = ?1 AND w.image_id = ?2",
                params![work_id, image_id],
                |r| Ok(Asset { mime: r.get(0)?, data: r.get(1)? }),
            )
            .optional()?;
        // У работ, запущенных до версии 27, картинки лежат в самой копии теста.
        Ok(match image {
            Some(image) => Some(image),
            None if self.work(work_id)?.is_none() => None,
            None => self.work_doc(work_id)?.assets.get(image_id).cloned(),
        })
    }

    /// Копия теста, с которой запущена работа (с правильными ответами), без картинок —
    /// они в [`Self::work_image`]. Кэшируется: копия неизменна, а читают её на каждый ответ каждого ученика.
    pub fn work_doc(&self, work_id: &str) -> AppResult<Arc<TestDoc>> {
        // Кэш и соединение не держим вместе: иначе два потока могут ждать друг друга вечно.
        let cached = self.work_doc_cache.lock().unwrap_or_else(|e| e.into_inner()).get(work_id).cloned();
        if let Some(doc) = cached {
            return Ok(doc);
        }
        let json: String = self.conn().query_row(
            "SELECT test_snapshot FROM works WHERE id = ?1",
            params![work_id],
            |r| r.get(0),
        )?;
        let mut doc = serde_json::from_str::<TestDoc>(&json)?;
        doc.unify_images();
        let doc = Arc::new(doc);
        let mut cache = self.work_doc_cache.lock().unwrap_or_else(|e| e.into_inner());
        if cache.len() >= 8 {
            cache.clear();
        }
        cache.insert(work_id.to_string(), doc.clone());
        Ok(doc)
    }

    /// Завершает работу: незаконченные попытки закрываются и проверяются по сохранённым ответам.
    pub fn end_work(&self, work_id: &str, now: u64) -> AppResult<()> {
        self.atomic(|| {
            let doc = self.work_doc(work_id)?;
            let open: Vec<String> = self
                .conn()
                .prepare("SELECT id FROM attempts WHERE work_id = ?1 AND status = 'in_progress'")?
                .query_map(params![work_id], |r| r.get(0))?
                .collect::<Result<_, _>>()?;
            for attempt_id in open {
                self.finish_attempt(&attempt_id, &doc, AttemptStatus::Closed, now)?;
            }
            self.conn().execute(
                "UPDATE works SET ended_at = ?2 WHERE id = ?1 AND ended_at IS NULL",
                params![work_id, now as i64],
            )?;
            Ok(())
        })
    }

    /// Добавляет время к работе с таймером.
    /// Сдвигает срок работы: `minutes` > 0 — добавить время, < 0 — убавить.
    /// Убавлять можно, пока до конца остаётся хотя бы 10 секунд (`now` — текущее время).
    pub fn extend_work(&self, work_id: &str, minutes: i32, now: u64) -> AppResult<Work> {
        self.atomic(|| {
            let work = self.work(work_id)?.ok_or_else(|| AppError::new("Работа не найдена"))?;
            if work.ended_at.is_some() {
                return Err(AppError::new("Работа уже завершена"));
            }
            if work.deadline_at.is_none() {
                return Err(AppError::new("У работы нет ограничения по времени"));
            }
            let deadline = work.deadline_at.unwrap_or(0) as i64 + i64::from(minutes) * 60_000;
            if minutes < 0 && deadline < now as i64 + 10_000 {
                return Err(AppError::new("Нельзя убавить: до конца останется слишком мало времени"));
            }
            self.conn().execute(
                "UPDATE works SET deadline_at = ?2 WHERE id = ?1",
                params![work_id, deadline],
            )?;
            self.work(work_id)?.ok_or_else(|| AppError::new("Работа не найдена"))
        })
    }

    /// Закрывает работы, у которых вышло время. Возвращает id закрытых.
    pub fn close_expired_works(&self, now: u64) -> AppResult<Vec<String>> {
        let expired = |w: &Work| w.ended_at.is_none() && w.deadline_at.is_some_and(|d| now > d + DEADLINE_GRACE_MS);
        let mut closed = Vec::new();
        for w in self.active_works()?.into_iter().filter(expired) {
            // Каждая работа — своя транзакция: сбой одной не должен оставить открытыми остальные.
            let done = self.atomic(|| {
                // Учитель мог только что добавить время.
                if !self.work(&w.id)?.is_some_and(|w| expired(&w)) {
                    return Ok(false);
                }
                self.end_work(&w.id, now)?;
                Ok(true)
            });
            match done {
                Ok(true) => closed.push(w.id),
                Ok(false) => {}
                Err(e) => eprintln!("не удалось закрыть работу по времени: {e}"),
            }
        }
        Ok(closed)
    }

    pub fn attempt(&self, work_id: &str, participant_id: &str) -> AppResult<Option<Attempt>> {
        Ok(self
            .conn()
            .query_row(
                &format!("SELECT {ATTEMPT_COLUMNS} FROM attempts WHERE work_id = ?1 AND participant_id = ?2"),
                params![work_id, participant_id],
                attempt_from_row,
            )
            .optional()?)
    }

    /// Попытка, перечитанная внутри операции: пока запрос шёл, её мог продолжить другой телефон.
    fn own_attempt(&self, attempt: &Attempt) -> AppResult<Attempt> {
        self.attempt_by_id(&attempt.id)?
            .filter(|a| a.participant_id == attempt.participant_id)
            .ok_or_else(|| AppError::closed("Работа не открыта"))
    }

    /// Сколько раз работу открывали, включая начатые заново: по этому числу варианты идут по кругу.
    fn opened_count(&self, work_id: &str) -> AppResult<usize> {
        Ok(self.conn().query_row("SELECT COUNT(*) FROM attempts WHERE work_id = ?1", [work_id], |r| r.get::<_, i64>(0))? as usize)
    }

    /// Участник, чья подпись ещё действует. Читать внутри `atomic`: сброс мог пройти, пока запрос шёл.
    pub(crate) fn signed_in(&self, participant_id: &str) -> AppResult<Participant> {
        let active: Option<bool> = self
            .conn()
            .query_row("SELECT removed = 0 FROM participants WHERE id = ?1", [participant_id], |r| r.get(0))
            .optional()?;
        self.participant(participant_id)?
            .filter(|_| active == Some(true))
            .ok_or_else(|| AppError::closed("Вы не подписаны в уроке"))
    }

    fn attempt_by_id(&self, id: &str) -> AppResult<Option<Attempt>> {
        Ok(self
            .conn()
            .query_row(&format!("SELECT {ATTEMPT_COLUMNS} FROM attempts WHERE id = ?1"), params![id], attempt_from_row)
            .optional()?)
    }

    /// Попытка ученика: существующая или новая (со своим порядком вопросов и вариантов).
    pub fn open_attempt(&self, work: &Work, participant_id: &str, now: u64) -> AppResult<Attempt> {
        self.atomic(|| {
            let participant = self.signed_in(participant_id)?;
            if let Some(a) = self.attempt(&work.id, participant_id)? {
                return Ok(a);
            }
            if self.work(&work.id)?.is_none_or(|w| w.ended_at.is_some()) {
                return Err(AppError::closed("Работа уже завершена"));
            }
            // Пока запрос шёл, учитель мог выдать ученику другую работу: пишут одну за раз.
            if self.work_for(&participant)?.is_none_or(|(w, _)| w.id != work.id) {
                return Err(AppError::closed("Эта работа уже завершена"));
            }
            let doc = self.work_doc(&work.id)?;
            // Вариант теста: по кругу в порядке входа или случайно.
            let variants = variant_ids(&doc);
            let variant: Option<String> = if variants.len() < 2 {
                variants.into_iter().next().flatten()
            } else {
                let index = match work.settings.variant_mode {
                    VariantMode::Off => 0,
                    VariantMode::Circle => self.opened_count(&work.id)? % variants.len(),
                    VariantMode::Random => fastrand::usize(..variants.len()),
                };
                variants[index].clone()
            };
            let questions = doc.variant_questions(variant.as_deref());
            let mut question_order: Vec<String> = questions.iter().map(|q| q.id.clone()).collect();
            if work.settings.shuffle_questions {
                fastrand::shuffle(&mut question_order);
            }
            let option_order: HashMap<String, Vec<String>> = questions
                .iter()
                .flat_map(|q| {
                    let mut entries = vec![(q.id.clone(), shown_order(q, work.settings.shuffle_options))];
                    if q.kind == "cloze" {
                        // Варианты пропусков с выбором перемешиваются у каждого ученика свои.
                        for g in ClozeData::of(q).gaps.iter().filter(|g| g.kind == "select") {
                            let mut ids: Vec<String> = g.options.iter().map(|o| o.id.clone()).collect();
                            fastrand::shuffle(&mut ids);
                            entries.push((gap_order_key(&q.id, &g.id), ids));
                        }
                    }
                    entries
                })
                .collect();

            self.conn().execute(
                "INSERT OR IGNORE INTO attempts (id, work_id, participant_id, status, started_at, question_order, option_order, variant)
                 VALUES (?1, ?2, ?3, 'in_progress', ?4, ?5, ?6, ?7)",
                params![
                    new_id(),
                    work.id,
                    participant_id,
                    now as i64,
                    serde_json::to_string(&question_order)?,
                    serde_json::to_string(&option_order)?,
                    variant
                ],
            )?;
            // INSERT OR IGNORE: при одновременном открытии с двух вкладок выживет одна попытка.
            self.attempt(&work.id, participant_id)?
                .ok_or_else(|| AppError::new("Не удалось начать работу"))
        })
    }

    pub fn answers(&self, attempt_id: &str) -> AppResult<HashMap<String, Answer>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT question_id, option_ids FROM answers WHERE attempt_id = ?1")?;
        let rows = stmt.query_map(params![attempt_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut map = HashMap::new();
        for row in rows {
            // Колонка исторически называется option_ids; в ней JSON ответа любого вида.
            let (q, json) = row?;
            map.insert(q, serde_json::from_str(&json).unwrap_or(Answer::Choice(Vec::new())));
        }
        Ok(map)
    }

    /// Сохраняет ответ на вопрос. Пустой ответ — ответ снят.
    pub fn save_answer(
        &self,
        work: &Work,
        attempt: &Attempt,
        question_id: &str,
        answer: &Answer,
        now: u64,
    ) -> AppResult<()> {
        self.atomic(|| {
            // Попытку и работу могли закрыть, пока запрос шёл: решает состояние в журнале.
            let work = &self.work(&work.id)?.ok_or_else(|| AppError::new("Работа не найдена"))?;
            let attempt = &self.own_attempt(attempt)?;
            self.signed_in(&attempt.participant_id)?;
            if attempt.status != AttemptStatus::InProgress || work.ended_at.is_some() {
                return Err(AppError::closed("Работа уже сдана"));
            }
            if work.deadline_at.is_some_and(|d| now > d + DEADLINE_GRACE_MS) {
                return Err(AppError::closed("Время вышло"));
            }
            let doc = self.work_doc(&work.id)?;
            let q = doc
                .questions
                .iter()
                .find(|q| q.id == question_id)
                .filter(|q| attempt.question_order.contains(&q.id)) // вопрос другого варианта — чужой
                .ok_or_else(|| AppError::new("Нет такого вопроса"))?;
            check_answer(q, answer)?;
            if work.settings.lock_answers {
                if answer.is_empty() {
                    let msg = if matches!(answer, Answer::Text(_)) { "Введите ответ" } else { "Выберите ответ" };
                    return Err(AppError::new(msg));
                }
                if let Some(saved) = self.answers(&attempt.id)?.get(question_id) {
                    // A lost acknowledgement is a retry, not an attempt to change the answer.
                    if saved == answer { return Ok(()); }
                    return Err(AppError::new("Ответ уже принят — изменить его нельзя"));
                }
            }

            if answer.is_empty() {
                self.conn().execute(
                    "DELETE FROM answers WHERE attempt_id = ?1 AND question_id = ?2",
                    params![attempt.id, question_id],
                )?;
            } else {
                self.conn().execute(
                    "INSERT INTO answers (attempt_id, question_id, option_ids, answered_at) VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT (attempt_id, question_id) DO UPDATE SET option_ids = ?3, answered_at = ?4",
                    params![attempt.id, question_id, serde_json::to_string(answer)?, now as i64],
                )?;
            }
            Ok(())
        })
    }

    /// Ученик сдаёт работу. Возвращает набранные баллы.
    pub fn submit_attempt(&self, work: &Work, attempt: &Attempt, now: u64) -> AppResult<f64> {
        self.atomic(|| {
            let attempt = &self.own_attempt(attempt)?;
            if attempt.status != AttemptStatus::InProgress {
                return Ok(attempt.score.unwrap_or(0.0));
            }
            self.signed_in(&attempt.participant_id)?;
            let doc = self.work_doc(&work.id)?;
            self.finish_attempt(&attempt.id, &doc, AttemptStatus::Submitted, now)
        })
    }

    fn finish_attempt(&self, attempt_id: &str, doc: &TestDoc, status: AttemptStatus, now: u64) -> AppResult<f64> {
        // Баллы — по ответам на этот момент, пока попытка ещё считается идущей.
        let score = self.store_scores(doc, attempt_id)?;
        self.conn().execute(
            "UPDATE attempts SET status = ?2, submitted_at = ?3 WHERE id = ?1 AND status = 'in_progress'",
            params![attempt_id, status.as_str(), now as i64],
        )?;
        Ok(score)
    }

    /// Прогресс всех учеников по работе.
    pub fn work_progress(&self, work: &Work) -> AppResult<Vec<AttemptProgress>> {
        let doc = self.work_doc(&work.id)?;
        let essays = essay_ids(&doc);
        let mut list = {
            let conn = self.conn();
            let mut stmt = conn.prepare(
                "SELECT a.participant_id, a.status, a.score,
                        (SELECT COUNT(*) FROM answers x WHERE x.attempt_id = a.id), a.id, a.variant
                 FROM attempts a WHERE a.work_id = ?1 AND a.discarded = 0",
            )?;
            let rows = stmt
                .query_map(params![work.id], |r| {
                    let variant: Option<String> = r.get(5)?;
                    Ok((
                        AttemptProgress {
                            activity: Default::default(),
                            watch: Default::default(),
                            participant_id: r.get(0)?,
                            status: AttemptStatus::parse(&r.get::<_, String>(1)?),
                            grade: None,
                            score: r.get(2)?,
                            answered: r.get(3)?,
                            correct: 0,
                            checkable: 0,
                            pending_review: false,
                            late_answers: 0,
                            max_score: 0.0,
                            variant: None,
                        },
                        r.get::<_, String>(4)?,
                        variant,
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            rows
        };
        let checked = self.auto_checked(&work.id, &doc)?;
        let attempts: HashMap<String, Attempt> = self.attempts(&work.id)?.into_iter().map(|a| (a.id.clone(), a)).collect();
        for (p, attempt_id, variant) in &mut list {
            if let Some(attempt) = attempts.get(attempt_id) {
                let (activity, watch) = self.activity_and_watch(attempt, work, crate::now_ms())?;
                p.activity = activity;
                p.watch = watch.brief();
            }
            if let Some((correct, checkable)) = checked.get(attempt_id) {
                p.correct = *correct;
                p.checkable = *checkable;
            }
            p.late_answers = self.late_not_counted(attempt_id)?;
            // Максимум и оценка — по варианту самого ученика.
            p.max_score = attempt_max(&doc, variant.as_deref());
            p.grade = p.score.map(|s| work.settings.grade_scale.grade(percent(s, p.max_score)));
            p.variant = variant.as_ref().and_then(|id| doc.variants.iter().find(|v| &v.id == id)).map(|v| v.name.clone());
            // Пока ученик пишет, проверять ещё нечего.
            if !essays.is_empty() && p.status != AttemptStatus::InProgress {
                p.pending_review = self.has_pending(attempt_id, &essays)?;
            }
        }
        Ok(list.into_iter().map(|(p, _, _)| p).collect())
    }

    /// По каждой попытке работы — сколько данных ответов верны и сколько из них проверяются автоматически.
    /// Развёрнутые ответы проверяет учитель, поэтому в процент верных они не входят.
    fn auto_checked(&self, work_id: &str, doc: &TestDoc) -> AppResult<HashMap<String, (u32, u32)>> {
        let scores = self.work_scores(doc, work_id)?;
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT a.attempt_id, a.question_id, a.option_ids
             FROM answers a JOIN attempts t ON t.id = a.attempt_id WHERE t.work_id = ?1",
        )?;
        let rows = stmt.query_map(params![work_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?;
        let mut out: HashMap<String, (u32, u32)> = HashMap::new();
        for row in rows {
            let (attempt_id, question_id, json) = row?;
            let Some(q) = doc.questions.iter().find(|q| q.id == question_id) else { continue };
            if q.kind == "essay" {
                continue;
            }
            let answer: Answer = serde_json::from_str(&json).unwrap_or(Answer::Choice(Vec::new()));
            if answer.is_empty() {
                continue;
            }
            let earned = scores.get(&attempt_id).and_then(|s| s.get(&question_id)).map_or(0.0, |c| c.earned);
            let counts = out.entry(attempt_id).or_insert((0, 0));
            counts.1 += 1;
            counts.0 += u32::from(earned > 0.0);
        }
        Ok(out)
    }

    /// Есть ли у попытки непроверенные развёрнутые ответы (пустой ответ проверки не требует).
    fn has_pending(&self, attempt_id: &str, essays: &[String]) -> AppResult<bool> {
        if essays.is_empty() {
            return Ok(false);
        }
        let answers = self.answers(attempt_id)?;
        let reviewed = self.reviews(attempt_id)?;
        Ok(essays.iter().any(|q| answers.get(q).is_some_and(|a| !a.is_empty()) && !reviewed.contains_key(q)))
    }

    /// Непроверенные развёрнутые ответы попытки?
    pub fn pending_review(&self, work: &Work, attempt_id: &str) -> AppResult<bool> {
        let essays = essay_ids(&*self.work_doc(&work.id)?);
        self.has_pending(attempt_id, &essays)
    }

    /// Оценки учителя по попытке: id вопроса → оценка.
    pub fn reviews(&self, attempt_id: &str) -> AppResult<HashMap<String, Review>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT question_id, manual_score, comment, reviewed_at FROM answers
             WHERE attempt_id = ?1 AND manual_score IS NOT NULL",
        )?;
        let rows = stmt.query_map(params![attempt_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                Review {
                    score: r.get(1)?,
                    comment: r.get(2)?,
                    reviewed_at: r.get::<_, Option<i64>>(3)?.unwrap_or(0) as u64,
                },
            ))
        })?;
        Ok(rows.collect::<Result<HashMap<_, _>, _>>()?)
    }

    /// Балл попытки: автопроверка + оценки учителя за развёрнутые ответы.
    #[cfg(test)]
    pub fn attempt_score(&self, doc: &TestDoc, attempt_id: &str) -> AppResult<f64> {
        // Считается по ответам заново, а не читается из журнала: этим тесты проверяют записанное.
        let reviews: f64 = self.reviews(attempt_id)?.values().map(|r| r.score).sum();
        Ok(grade(doc, &self.answers(attempt_id)?) + reviews)
    }

    /// Учитель ставит (или снимает — `score = None`) балл за развёрнутый ответ.
    /// Пересчитывает балл попытки и возвращает его.
    pub fn review_answer(
        &self,
        work: &Work,
        attempt: &Attempt,
        question_id: &str,
        score: Option<f64>,
        comment: Option<&str>,
        now: u64,
    ) -> AppResult<f64> {
        self.atomic(|| {
            let doc = self.work_doc(&work.id)?;
            let q = doc
                .questions
                .iter()
                .find(|q| q.id == question_id)
                .ok_or_else(|| AppError::new("Нет такого вопроса"))?;
            let attempt = &self.attempt_by_id(&attempt.id)?.ok_or_else(|| AppError::new("У ученика нет работы"))?;
            if q.kind != "essay" {
                return Err(AppError::new("Этот вопрос проверяется автоматически"));
            }
            if attempt.status == AttemptStatus::InProgress {
                return Err(AppError::new("Ученик ещё пишет работу"));
            }
            if let Some(s) = score {
                let halves = s * 2.0;
                if !s.is_finite() || s < 0.0 || s > q.points || (s != q.points && (halves - halves.round()).abs() > 1e-9) {
                    return Err(AppError::new(format!("Балл — от 0 до {} с шагом 0,5", crate::history::num(q.points))));
                }
            }
            let has_answer = self.answers(&attempt.id)?.get(question_id).is_some_and(|a| !a.is_empty());
            if !has_answer {
                return Err(AppError::new("Ученик не ответил на этот вопрос"));
            }
            let comment = comment.map(str::trim).filter(|c| !c.is_empty()).map(|c| c.chars().take(1000).collect::<String>());
            let reviewed_at = score.map(|_| now as i64);
            let comment = score.and(comment);
            self.conn().execute(
                "UPDATE answers SET manual_score = ?3, comment = ?4, reviewed_at = ?5
                 WHERE attempt_id = ?1 AND question_id = ?2",
                params![attempt.id, question_id, score, comment, reviewed_at],
            )?;
            self.store_scores(&doc, &attempt.id)
        })
    }

    /// Учитель открывает результаты ученикам (политика «по кнопке»).
    pub fn release_results(&self, work_id: &str, now: u64) -> AppResult<()> {
        self.conn().execute(
            "UPDATE works SET results_released_at = ?2 WHERE id = ?1 AND results_released_at IS NULL",
            params![work_id, now as i64],
        )?;
        Ok(())
    }

    /// Все попытки работы, кроме начатых заново.
    pub fn attempts(&self, work_id: &str) -> AppResult<Vec<Attempt>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(&format!("SELECT {ATTEMPT_COLUMNS} FROM attempts WHERE work_id = ?1 AND discarded = 0"))?;
        let list = stmt.query_map(params![work_id], attempt_from_row)?.collect::<Result<Vec<_>, _>>()?;
        Ok(list)
    }

    /// Все работы урока по порядку проведения.
    pub fn lesson_works(&self, lesson_id: &str) -> AppResult<Vec<Work>> {
        let conn = self.conn();
        let mut stmt =
            conn.prepare(&format!("SELECT {WORK_COLUMNS} FROM works WHERE lesson_id = ?1 ORDER BY started_at"))?;
        let list = stmt.query_map(params![lesson_id], work_from_row)?.collect::<Result<Vec<_>, _>>()?;
        Ok(list)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::lessons::{JoinRequest, LessonMode};
    use crate::test_file::{AnswerOption, Variant};
    use std::collections::BTreeMap;

    pub fn sample_doc() -> TestDoc {
        let opt = |id: &str, correct: bool| AnswerOption { id: id.into(), text: id.into(), image_id: None, correct };
        TestDoc {
            title: "Дроби".into(),
            subject: String::new(),
            author: String::new(),
            grade_level: String::new(),
            difficulty: String::new(),
            created_at: 0,
            updated_at: 0,
            settings: serde_json::json!({}),
            questions: vec![
                Question {
                    id: "q1".into(),
                    kind: "single".into(),
                    text: "1/2+1/4".into(),
                    image_id: None,
                    points: 1.0,
                    data: serde_json::json!({}),
                    options: vec![opt("a", true), opt("b", false), opt("c", false)],
                },
                Question {
                    id: "q2".into(),
                    kind: "multiple".into(),
                    text: "=1/2".into(),
                    image_id: None,
                    points: 2.0,
                    data: serde_json::json!({}),
                    options: vec![opt("d", true), opt("e", false), opt("f", true)],
                },
            ],
            variants: vec![],
            assets: BTreeMap::new(),
        }
    }

    /// Урок с одним подписавшимся учеником и запущенной работой.
    pub fn setup(settings: WorkSettings) -> (Journal, Work, String) {
        let j = Journal::in_memory().unwrap();
        let l = j.start_lesson(LessonMode::Open, None, None, 1_000).unwrap();
        let p = j
            .join_lesson(&JoinRequest { lesson_id: l.id.clone(), student_id: None, name: Some("Иванов Иван".into()), code: Some(l.join_code.clone()) }, 1_000)
            .unwrap()
            .participant;
        let w = j.start_work(&l.id, &sample_doc(), None, &settings, None, 10_000).unwrap();
        (j, w, p.id)
    }

    pub fn pick(v: &[&str]) -> Answer {
        Answer::Choice(v.iter().map(|s| s.to_string()).collect())
    }

    #[test]
    fn review_locked_retry_and_stale_lesson() {
        let (j, w, pid) = setup(WorkSettings { lock_answers: true, ..Default::default() });
        let a = j.open_attempt(&w, &pid, 11_000).unwrap();
        j.save_answer(&w, &a, "q1", &pick(&["a"]), 12_000).unwrap();
        assert!(j.save_answer(&w, &a, "q1", &pick(&["a"]), 13_000).is_ok(), "identical retry must succeed");
        assert!(j.save_answer(&w, &a, "q1", &pick(&["b"]), 13_000).is_err());
        j.end_stale_lessons(50_000_000, 43_200_000).unwrap();
        assert!(j.work(&w.id).unwrap().unwrap().ended_at.is_some());
        let a = j.attempt(&w.id, &pid).unwrap().unwrap();
        assert_eq!(a.status, AttemptStatus::Closed);
        assert_eq!(a.score, Some(1.0));
    }

    #[test]
    fn review_free_qr_stays_open_after_assignment() {
        let (j, w, _) = setup(WorkSettings::default());
        j.end_work(&w.id, 11_000).unwrap();
        let w = j.start_work(&w.lesson_id, &sample_doc(), None, &WorkSettings::default(), Some(&[]), 12_000).unwrap();
        assert!(j.work_open_to(&w, "student-a").unwrap());
        j.assign_to_work(&w, "student-a").unwrap();
        let w = j.work(&w.id).unwrap().unwrap();
        assert!(j.work_open_to(&w, "student-b").unwrap(), "a free QR must remain free");
    }

    #[test]
    fn review_essay_public_limit() {
        let mut q = sample_doc().questions.remove(0);
        q.kind = "essay".into();
        for limit in [500, 1000, 2000, 5000] {
            q.data = serde_json::json!({ "maxLength": limit });
            assert_eq!(public_data(&q, &HashMap::new())["maxLength"], limit);
        }
    }

    #[test]
    fn grade_scale() {
        let g = GradeScale::default();
        assert_eq!(g.grade(100.0), 5);
        assert_eq!(g.grade(85.0), 5);
        assert_eq!(g.grade(84.9), 4);
        assert_eq!(g.grade(70.0), 4);
        assert_eq!(g.grade(50.0), 3);
        assert_eq!(g.grade(49.9), 2);
        assert_eq!(percent(1.0, 3.0).round(), 33.0);
        assert_eq!(percent(1.0, 0.0), 0.0);
    }

    #[test]
    fn grading_is_all_or_nothing() {
        let doc = sample_doc();
        let q2 = &doc.questions[1];
        assert_eq!(grade_question(q2, &pick(&["d", "f"])), 2.0);
        assert_eq!(grade_question(q2, &pick(&["f", "d"])), 2.0);
        assert_eq!(grade_question(q2, &pick(&["d"])), 0.0);
        assert_eq!(grade_question(q2, &pick(&["d", "e", "f"])), 0.0);
        assert_eq!(grade_question(q2, &pick(&[])), 0.0);

        let mut answers = HashMap::new();
        answers.insert("q1".to_string(), pick(&["a"]));
        answers.insert("q2".to_string(), pick(&["d"]));
        assert_eq!(grade(&doc, &answers), 1.0);
    }

    #[test]
    fn validation_messages_point_to_question() {
        let mut doc = sample_doc();
        doc.questions[1].options.iter_mut().for_each(|o| o.correct = false);
        assert_eq!(
            validate_test(&doc).unwrap_err().0,
            "Вопрос 2: не отмечен правильный ответ. Исправьте тест в конструкторе."
        );
        doc.questions.clear();
        assert!(validate_test(&doc).is_err());

        let mut doc = sample_doc();
        doc.questions[0].options[1].correct = true;
        assert!(validate_test(&doc).unwrap_err().0.contains("«один ответ»"));
    }

    #[test]
    fn start_work_rules() {
        let (j, w, _) = setup(WorkSettings { timer_minutes: Some(15), ..Default::default() });
        assert_eq!(w.max_score, 3.0);
        assert_eq!(w.question_count, 2);
        assert_eq!(w.deadline_at, Some(10_000 + 15 * 60_000));
        assert_eq!(j.active_works().unwrap()[0].id, w.id);
        // Вторая работа «для всех», пока идёт первая, — нельзя.
        assert!(j.start_work(&w.lesson_id, &sample_doc(), None, &WorkSettings::default(), None, 11_000).is_err());
        // После завершения — можно.
        j.end_work(&w.id, 12_000).unwrap();
        assert!(j.active_works().unwrap().is_empty());
        assert!(j.start_work(&w.lesson_id, &sample_doc(), None, &WorkSettings::default(), None, 13_000).is_ok());
    }

    #[test]
    fn answer_submit_and_score() {
        let (j, w, pid) = setup(WorkSettings::default());
        let a = j.open_attempt(&w, &pid, 11_000).unwrap();
        // Повторное открытие — та же попытка.
        assert_eq!(j.open_attempt(&w, &pid, 12_000).unwrap().id, a.id);

        j.save_answer(&w, &a, "q1", &pick(&["b"]), 12_000).unwrap();
        j.save_answer(&w, &a, "q1", &pick(&["a"]), 13_000).unwrap(); // передумал
        j.save_answer(&w, &a, "q2", &pick(&["d", "f"]), 13_000).unwrap();
        j.save_answer(&w, &a, "q2", &pick(&[]), 14_000).unwrap(); // снял ответ
        j.save_answer(&w, &a, "q2", &pick(&["f", "d"]), 15_000).unwrap();

        let progress = j.work_progress(&w).unwrap();
        assert_eq!(progress[0].answered, 2);
        assert_eq!(progress[0].status, AttemptStatus::InProgress);
        // Учитель видит процент верных, пока работа идёт: оба ответа верны.
        assert_eq!((progress[0].correct, progress[0].checkable), (2, 2));

        j.save_answer(&w, &a, "q1", &pick(&["b"]), 15_500).unwrap(); // ошибся
        let progress = j.work_progress(&w).unwrap();
        assert_eq!((progress[0].correct, progress[0].checkable), (1, 2), "неверный ответ виден сразу");
        j.save_answer(&w, &a, "q1", &pick(&["a"]), 15_600).unwrap();

        assert_eq!(j.submit_attempt(&w, &a, 16_000).unwrap(), 3.0);
        let a = j.attempt(&w.id, &pid).unwrap().unwrap();
        assert_eq!(a.status, AttemptStatus::Submitted);
        assert_eq!(a.score, Some(3.0));
        // После сдачи ответы не принимаются.
        assert!(j.save_answer(&w, &a, "q1", &pick(&["b"]), 17_000).is_err());
    }

    #[test]
    fn live_percent_leaves_essays_to_the_teacher() {
        let mut doc = sample_doc();
        doc.questions.push(essay_question());
        let j = Journal::in_memory().unwrap();
        let l = j.start_lesson(LessonMode::Open, None, None, 1_000).unwrap();
        let joined = j
            .join_lesson(&JoinRequest { lesson_id: l.id.clone(), student_id: None, name: Some("Иванов Иван".into()), code: Some(l.join_code.clone()) }, 1_000)
            .unwrap();
        let w = j.start_work(&l.id, &doc, None, &WorkSettings::default(), None, 10_000).unwrap();
        let a = j.open_attempt(&w, &joined.participant.id, 11_000).unwrap();

        let live = || {
            let p = j.work_progress(&w).unwrap().remove(0);
            (p.answered, p.correct, p.checkable)
        };
        assert_eq!(live(), (0, 0, 0), "нет ответов — нет и процента");
        j.save_answer(&w, &a, "q1", &pick(&["a"]), 12_000).unwrap(); // верно
        assert_eq!(live(), (1, 1, 1));
        // Развёрнутый ответ ждёт учителя: в процент верных не входит, в «отвечено» — входит.
        j.save_answer(&w, &a, "e", &Answer::Text("Ходил в школу".into()), 12_500).unwrap();
        assert_eq!(live(), (2, 1, 1));
    }

    #[test]
    fn locked_answers_cannot_change() {
        let (j, w, pid) = setup(WorkSettings { lock_answers: true, ..Default::default() });
        let a = j.open_attempt(&w, &pid, 11_000).unwrap();
        assert!(j.save_answer(&w, &a, "q1", &pick(&[]), 12_000).is_err(), "пустой ответ не принимается");
        j.save_answer(&w, &a, "q1", &pick(&["b"]), 12_000).unwrap();
        let err = j.save_answer(&w, &a, "q1", &pick(&["a"]), 13_000).unwrap_err();
        assert!(err.0.contains("изменить его нельзя"));
        // Засчитан первый (принятый) ответ.
        assert_eq!(j.answers(&a.id).unwrap()["q1"], pick(&["b"]));
        // Без запрета — перевыбор работает (по умолчанию).
        assert!(!WorkSettings::default().lock_answers);
        assert!(WorkSettings::default().allow_download);
    }

    #[test]
    fn invalid_answers_rejected() {
        let (j, w, pid) = setup(WorkSettings::default());
        let a = j.open_attempt(&w, &pid, 11_000).unwrap();
        assert!(j.save_answer(&w, &a, "q1", &pick(&["a", "b"]), 12_000).is_err()); // один ответ
        assert!(j.save_answer(&w, &a, "q1", &pick(&["zzz"]), 12_000).is_err());
        assert!(j.save_answer(&w, &a, "q1", &pick(&["d"]), 12_000).is_err()); // вариант из другого вопроса
        assert!(j.save_answer(&w, &a, "q9", &pick(&["a"]), 12_000).is_err());
        assert!(j.save_answer(&w, &a, "q2", &pick(&["d", "d"]), 12_000).is_err());
    }

    #[test]
    fn timer_closes_work_and_grades_saved_answers() {
        let (j, w, pid) = setup(WorkSettings { timer_minutes: Some(1), ..Default::default() });
        let a = j.open_attempt(&w, &pid, 11_000).unwrap();
        j.save_answer(&w, &a, "q1", &pick(&["a"]), 20_000).unwrap();
        let deadline = w.deadline_at.unwrap();

        // В пределах запаса на задержку сети ответ ещё принимается.
        j.save_answer(&w, &a, "q2", &pick(&["e"]), deadline + 1_000).unwrap();
        assert!(j.save_answer(&w, &a, "q2", &pick(&["d", "f"]), deadline + DEADLINE_GRACE_MS + 1).is_err());

        assert!(j.close_expired_works(deadline).unwrap().is_empty());
        assert_eq!(j.close_expired_works(deadline + DEADLINE_GRACE_MS + 1).unwrap(), std::slice::from_ref(&w.id));
        let a = j.attempt(&w.id, &pid).unwrap().unwrap();
        assert_eq!(a.status, AttemptStatus::Closed);
        assert_eq!(a.score, Some(1.0));
        // Опоздавший ученик не может начать завершённую работу.
        let w = j.work(&w.id).unwrap().unwrap();
        assert!(j.open_attempt(&w, "другой", 1).is_err());
    }

    #[test]
    fn extend_moves_deadline() {
        let (j, w, _) = setup(WorkSettings { timer_minutes: Some(10), ..Default::default() });
        let w2 = j.extend_work(&w.id, 5, 20_000).unwrap();
        assert_eq!(w2.deadline_at, Some(w.deadline_at.unwrap() + 5 * 60_000));
        // Убавить на минуту можно, пока остаётся время.
        let w3 = j.extend_work(&w.id, -1, 20_000).unwrap();
        assert_eq!(w3.deadline_at, Some(w.deadline_at.unwrap() + 4 * 60_000));
        // Нельзя убавить так, чтобы срок оказался в прошлом (или меньше 10 секунд).
        let near = w3.deadline_at.unwrap() - 30_000;
        assert!(j.extend_work(&w.id, -1, near).is_err());
        assert_eq!(j.work(&w.id).unwrap().unwrap().deadline_at, w3.deadline_at);

        let (j, w, _) = setup(WorkSettings::default());
        assert!(j.extend_work(&w.id, 5, 1).is_err());
    }

    #[test]
    fn shuffle_gives_each_student_a_complete_order() {
        let (j, w, pid) = setup(WorkSettings { shuffle_questions: true, shuffle_options: true, ..Default::default() });
        let a = j.open_attempt(&w, &pid, 11_000).unwrap();
        let mut q = a.question_order.clone();
        q.sort();
        assert_eq!(q, ["q1", "q2"]);
        let mut o = a.option_order["q2"].clone();
        o.sort();
        assert_eq!(o, ["d", "e", "f"]);
    }

    #[test]
    fn parallel_works_for_groups() {
        let j = Journal::in_memory().unwrap();
        let c = j.create_class("6Б", 1).unwrap();
        let s = j.add_students(&c.id, &["Аов А".into(), "Бов Б".into(), "Вов В".into()], 1).unwrap().added;
        let l = j.start_lesson(LessonMode::Named, Some(&c.id), None, 1_000).unwrap();
        let join = |sid: &str, t| {
            j.join_lesson(&JoinRequest { lesson_id: l.id.clone(), student_id: Some(sid.into()), name: None, code: Some(l.join_code.clone()) }, t)
                .unwrap()
                .participant
        };
        let a = join(&s[0].id, 2_000);
        let b = join(&s[1].id, 2_000);
        let set = WorkSettings::default();
        let start = |list: Option<&[String]>, t| j.start_work(&l.id, &sample_doc(), None, &set, list, t);
        let work_of = |p: &Participant| j.work_for(p).unwrap().map(|(w, active)| (w.id, active));

        // Вариант 1 — Аову (по участнику) и ещё не подключившемуся Вову (по ученику класса).
        let w1 = start(Some(&[a.id.clone(), s[2].id.clone()]), 10_000).unwrap();
        // Вариант 2 — всем остальным.
        let w2 = start(None, 11_000).unwrap();
        assert_eq!(work_of(&a), Some((w1.id.clone(), true)));
        assert_eq!(work_of(&b), Some((w2.id.clone(), true)));
        let v = join(&s[2].id, 12_000);
        assert_eq!(work_of(&v), Some((w1.id.clone(), true)));

        // Ещё одна работа «для всех», пустой список, занятые ученики — нельзя.
        assert!(start(None, 13_000).is_err());
        assert!(start(Some(&[s[0].id.clone()]), 13_000).unwrap_err().to_string().contains("Аов А"));
        j.open_attempt(&w2, &b.id, 13_000).unwrap();
        assert!(start(Some(std::slice::from_ref(&b.id)), 14_000).is_err());

        // Вариант 1 завершён: Аов видит свою (завершённую) работу, а не вариант 2.
        let att = j.open_attempt(&w1, &a.id, 15_000).unwrap();
        j.submit_attempt(&w1, &att, 16_000).unwrap();
        j.end_work(&w1.id, 17_000).unwrap();
        assert_eq!(work_of(&a), Some((w1.id.clone(), false)));
        assert_eq!(work_of(&b), Some((w2.id.clone(), true)));
        assert_eq!(j.current_batch(&l.id).unwrap().len(), 2);

        // Когда всё закончилось, следующая работа начинает новую «пачку» на пульте.
        j.end_work(&w2.id, 18_000).unwrap();
        let w3 = start(None, 19_000).unwrap();
        let batch: Vec<String> = j.current_batch(&l.id).unwrap().into_iter().map(|w| w.id).collect();
        assert_eq!(batch, std::slice::from_ref(&w3.id));
        assert_eq!(work_of(&a), Some((w3.id, true)));
    }

    #[test]
    fn ending_lesson_hides_work() {
        let (j, w, _) = setup(WorkSettings::default());
        j.end_lesson(&w.lesson_id, 20_000).unwrap();
        assert!(j.active_works().unwrap().is_empty());
    }

    /// Тест из `sample_doc` плюс краткий ответ q3 и «верно / неверно» q4.
    pub fn sample_doc_all_types() -> TestDoc {
        let mut doc = sample_doc();
        let opt = |id: &str, text: &str, correct: bool| AnswerOption { id: id.into(), text: text.into(), image_id: None, correct };
        doc.questions.push(Question {
            id: "q3".into(),
            kind: "short".into(),
            text: "1/4 + 1/4 = ?".into(),
            image_id: None,
            points: 1.0,
            data: serde_json::json!({ "answers": ["0,5", "половина"], "numeric": false }),
            options: vec![],
        });
        doc.questions.push(Question {
            id: "q4".into(),
            kind: "truefalse".into(),
            text: "1/2 > 1/3".into(),
            image_id: None,
            points: 1.0,
            data: serde_json::json!({}),
            options: vec![opt("t", "Верно", true), opt("f", "Неверно", false)],
        });
        doc
    }

    /// Урок + работа по `sample_doc_all_types`.
    pub fn setup_all_types(settings: WorkSettings) -> (Journal, Work, String) {
        let j = Journal::in_memory().unwrap();
        let l = j.start_lesson(LessonMode::Open, None, None, 1_000).unwrap();
        let p = j
            .join_lesson(&JoinRequest { lesson_id: l.id.clone(), student_id: None, name: Some("Иванов Иван".into()), code: Some(l.join_code.clone()) }, 1_000)
            .unwrap()
            .participant;
        let w = j.start_work(&l.id, &sample_doc_all_types(), None, &settings, None, 10_000).unwrap();
        (j, w, p.id)
    }

    #[test]
    fn grading_by_type() {
        let doc = sample_doc_all_types();
        let (q3, q4) = (&doc.questions[2], &doc.questions[3]);
        assert_eq!(grade_question(q3, &Answer::Text("1/2".into())), 1.0);
        assert_eq!(grade_question(q3, &Answer::Text("Половина".into())), 1.0);
        assert_eq!(grade_question(q3, &Answer::Text("0,25".into())), 0.0);
        assert_eq!(grade_question(q3, &pick(&["a"])), 0.0, "выбор вместо текста — неверно");
        assert_eq!(grade_question(q4, &pick(&["t"])), 1.0);
        assert_eq!(grade_question(q4, &pick(&["f"])), 0.0);
    }

    #[test]
    fn validation_by_type() {
        assert!(validate_test(&sample_doc_all_types()).is_ok());
        let broken = |f: &dyn Fn(&mut TestDoc)| {
            let mut d = sample_doc_all_types();
            f(&mut d);
            validate_test(&d).unwrap_err().to_string()
        };
        assert!(broken(&|d| d.questions[2].data = serde_json::json!({ "answers": ["  "] })).contains("не указан верный ответ"));
        assert!(broken(&|d| d.questions[2].data = serde_json::json!({ "answers": ["abc"], "numeric": true }))
            .contains("не числом"));
        assert!(broken(&|d| {
            d.questions[3].options.pop();
        })
        .contains("ровно два"));
        assert!(broken(&|d| d.questions[3].options[1].correct = true).contains("один правильный"));
        assert!(broken(&|d| d.questions[0].kind = "hologram".into()).contains("неизвестный тип"));
    }

    #[test]
    fn text_answers_are_saved_and_graded() {
        let (j, w, pid) = setup_all_types(WorkSettings::default());
        let a = j.open_attempt(&w, &pid, 11_000).unwrap();
        j.save_answer(&w, &a, "q3", &Answer::Text("1/2".into()), 12_000).unwrap();
        j.save_answer(&w, &a, "q4", &pick(&["t"]), 12_000).unwrap();
        assert_eq!(j.answers(&a.id).unwrap()["q3"], Answer::Text("1/2".into()));
        // форма ответа должна соответствовать типу
        assert!(j.save_answer(&w, &a, "q3", &pick(&["a"]), 12_000).is_err());
        assert!(j.save_answer(&w, &a, "q1", &Answer::Text("a".into()), 12_000).is_err());
        assert!(j.save_answer(&w, &a, "q4", &pick(&["t", "f"]), 12_000).is_err());
        assert!(j.save_answer(&w, &a, "q3", &Answer::Text("9".repeat(201)), 12_000).is_err());
        // пустой текст снимает ответ
        j.save_answer(&w, &a, "q3", &Answer::Text(" ".into()), 12_500).unwrap();
        assert!(!j.answers(&a.id).unwrap().contains_key("q3"));
        j.save_answer(&w, &a, "q3", &Answer::Text("0.5".into()), 13_000).unwrap();
        assert_eq!(j.submit_attempt(&w, &a, 14_000).unwrap(), 2.0);
    }

    #[test]
    fn locked_text_answer() {
        let (j, w, pid) = setup_all_types(WorkSettings { lock_answers: true, ..Default::default() });
        let a = j.open_attempt(&w, &pid, 11_000).unwrap();
        assert_eq!(j.save_answer(&w, &a, "q3", &Answer::Text("".into()), 12_000).unwrap_err().to_string(), "Введите ответ");
        j.save_answer(&w, &a, "q3", &Answer::Text("1".into()), 12_000).unwrap();
        assert!(j.save_answer(&w, &a, "q3", &Answer::Text("2".into()), 12_000).is_err());
    }

    pub fn matching_question() -> Question {
        Question {
            id: "m".into(),
            kind: "matching".into(),
            text: "Столицы".into(),
            image_id: None,
            points: 2.0,
            data: serde_json::json!({
                "pairs": [
                    { "id": "p1", "left": "Франция", "right": "Париж" },
                    { "id": "p2", "left": "Италия", "right": "Рим" }
                ],
                "extras": [{ "id": "x1", "text": "Лондон" }]
            }),
            options: vec![],
        }
    }

    pub fn ordering_question() -> Question {
        Question {
            id: "o".into(),
            kind: "ordering".into(),
            text: "По возрастанию".into(),
            image_id: None,
            points: 1.0,
            data: serde_json::json!({ "items": [
                { "id": "i1", "text": "1/4" }, { "id": "i2", "text": "1/3" }, { "id": "i3", "text": "1/2" }
            ] }),
            options: vec![],
        }
    }

    pub fn map(pairs: &[(&str, &str)]) -> Answer {
        Answer::Map(pairs.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect())
    }

    #[test]
    fn matching_and_ordering_grading() {
        let m = matching_question();
        assert_eq!(grade_question(&m, &map(&[("p1", "p1"), ("p2", "p2")])), 2.0);
        assert_eq!(grade_question(&m, &map(&[("p1", "p1"), ("p2", "x1")])), 0.0);
        assert_eq!(grade_question(&m, &map(&[("p1", "p1")])), 0.0, "не все пары");
        let o = ordering_question();
        assert_eq!(grade_question(&o, &pick(&["i1", "i2", "i3"])), 1.0);
        assert_eq!(grade_question(&o, &pick(&["i2", "i1", "i3"])), 0.0);
    }

    #[test]
    fn matching_and_ordering_validation() {
        let mut doc = sample_doc();
        doc.questions = vec![matching_question(), ordering_question()];
        assert!(validate_test(&doc).is_ok());
        let mut bad = doc.clone();
        bad.questions[0].data["pairs"].as_array_mut().unwrap().pop();
        assert!(validate_test(&bad).unwrap_err().to_string().contains("минимум 2 пары"));
        let mut bad = doc.clone();
        bad.questions[0].data["pairs"][0]["right"] = serde_json::json!("");
        assert!(validate_test(&bad).unwrap_err().to_string().contains("пустая"));
        let mut bad = doc.clone();
        bad.questions[1].data["items"] = serde_json::json!([{ "id": "i1", "text": "a" }]);
        assert!(validate_test(&bad).unwrap_err().to_string().contains("минимум 2 элемента"));
    }

    #[test]
    fn answer_shape_for_new_types() {
        let m = matching_question();
        assert!(check_answer(&m, &map(&[("p1", "x1")])).is_ok());
        assert!(check_answer(&m, &map(&[("zz", "p1")])).is_err(), "нет такого левого");
        assert!(check_answer(&m, &map(&[("p1", "zz")])).is_err(), "нет такого правого");
        assert!(check_answer(&m, &map(&[("p1", "p2"), ("p2", "p2")])).is_err(), "правый занят дважды");
        let o = ordering_question();
        assert!(check_answer(&o, &pick(&["i3", "i1", "i2"])).is_ok());
        assert!(check_answer(&o, &pick(&["i1", "i2"])).is_err(), "не все элементы");
        assert!(check_answer(&o, &pick(&["i1", "i1", "i2"])).is_err());
    }

    #[test]
    fn ordering_is_always_shuffled() {
        let mut doc = sample_doc();
        doc.questions = vec![ordering_question(), matching_question()];
        for n in 0..20 {
            let j = Journal::in_memory().unwrap();
            let l = j.start_lesson(LessonMode::Open, None, None, 1_000).unwrap();
            let p = j
                .join_lesson(&JoinRequest { lesson_id: l.id.clone(), student_id: None, name: Some("Иванов Иван".into()), code: Some(l.join_code.clone()) }, 1_000)
                .unwrap()
                .participant;
            let w = j.start_work(&l.id, &doc, None, &WorkSettings::default(), None, 10_000).unwrap();
            let a = j.open_attempt(&w, &p.id, 11_000 + n).unwrap();
            let o = &a.option_order["o"];
            assert_ne!(o, &vec!["i1".to_string(), "i2".into(), "i3".into()]);
            let mut sorted = o.clone();
            sorted.sort();
            assert_eq!(sorted, vec!["i1", "i2", "i3"]);
            assert_eq!(a.option_order["m"].len(), 3);
        }
    }

    pub fn cloze_question() -> Question {
        Question {
            id: "c".into(),
            kind: "cloze".into(),
            text: "Вставьте пропущенные слова".into(),
            image_id: None,
            points: 2.0,
            data: serde_json::json!({
                "passage": "Столица Франции — {{g1}}, а 2+2={{g2}}",
                "gaps": [
                    { "id": "g1", "kind": "input", "answers": ["Париж", "Paris"], "options": [], "correct": null },
                    { "id": "g2", "kind": "select", "answers": [],
                      "options": [{ "id": "o1", "text": "4" }, { "id": "o2", "text": "5" }], "correct": "o1" }
                ]
            }),
            options: vec![],
        }
    }

    #[test]
    fn cloze_grading_validation_and_shape() {
        let c = cloze_question();
        assert_eq!(grade_question(&c, &map(&[("g1", "париж"), ("g2", "o1")])), 2.0);
        assert_eq!(grade_question(&c, &map(&[("g1", " Paris. "), ("g2", "o1")])), 2.0);
        assert_eq!(grade_question(&c, &map(&[("g1", "Лондон"), ("g2", "o1")])), 0.0);
        assert_eq!(grade_question(&c, &map(&[("g1", "Париж")])), 0.0, "не все пропуски");
        assert_eq!(grade_question(&c, &map(&[("g1", "Париж"), ("g2", "o2")])), 0.0);

        assert!(check_answer(&c, &map(&[("g1", "x"), ("g2", "")])).is_ok());
        assert!(check_answer(&c, &map(&[("zz", "x")])).is_err());
        assert!(check_answer(&c, &map(&[("g2", "o9")])).is_err());
        assert!(check_answer(&c, &map(&[("g1", &"я".repeat(101))])).is_err());
        assert!(check_answer(&c, &pick(&["a"])).is_err());

        let mut doc = sample_doc();
        doc.questions = vec![c];
        assert!(validate_test(&doc).is_ok());
        let msg = |f: &dyn Fn(&mut TestDoc)| {
            let mut d = doc.clone();
            f(&mut d);
            validate_test(&d).unwrap_err().to_string()
        };
        assert!(msg(&|d| d.questions[0].data["passage"] = serde_json::json!("Нет пропусков")).contains("нет ни одного пропуска"));
        assert!(msg(&|d| d.questions[0].data["passage"] = serde_json::json!("{{g1}} {{g3}}")).contains("пропуск без ответа"));
        assert!(msg(&|d| d.questions[0].data["gaps"][0]["answers"] = serde_json::json!([" "])).contains("не указан верный ответ"));
        assert!(msg(&|d| d.questions[0].data["gaps"][1]["correct"] = serde_json::json!("zz")).contains("не отмечен верный вариант"));
        assert!(msg(&|d| {
            d.questions[0].data["gaps"][1]["options"].as_array_mut().unwrap().pop();
        })
        .contains("минимум 2 варианта"));
    }

    #[test]
    fn cloze_gap_options_are_shuffled_per_attempt() {
        let mut doc = sample_doc();
        doc.questions = vec![cloze_question()];
        let j = Journal::in_memory().unwrap();
        let l = j.start_lesson(LessonMode::Open, None, None, 1_000).unwrap();
        let p = j
            .join_lesson(&JoinRequest { lesson_id: l.id.clone(), student_id: None, name: Some("Иванов Иван".into()), code: Some(l.join_code.clone()) }, 1_000)
            .unwrap()
            .participant;
        let w = j.start_work(&l.id, &doc, None, &WorkSettings::default(), None, 10_000).unwrap();
        let a = j.open_attempt(&w, &p.id, 11_000).unwrap();
        let mut ids = a.option_order["c/g2"].clone();
        ids.sort();
        assert_eq!(ids, vec!["o1", "o2"]);
        let shown = public_data(&doc.questions[0], &a.option_order);
        assert!(!shown.to_string().contains("Париж"));
        assert!(!shown.to_string().contains("correct"));
        assert_eq!(shown["gaps"][1]["options"].as_array().unwrap().len(), 2);
    }

    pub fn essay_question() -> Question {
        Question {
            id: "e".into(),
            kind: "essay".into(),
            text: "Опишите свой день".into(),
            image_id: None,
            points: 3.0,
            data: serde_json::json!({ "maxLength": 50 }),
            options: vec![],
        }
    }

    #[test]
    fn essay_shape_and_review_flow() {
        let e = essay_question();
        assert_eq!(grade_question(&e, &Answer::Text("Много слов".into())), 0.0, "автоматически — ноль");
        assert!(check_answer(&e, &Answer::Text("коротко".into())).is_ok());
        assert!(check_answer(&e, &Answer::Text("я".repeat(51))).is_err());
        assert!(check_answer(&e, &pick(&["a"])).is_err());

        let mut doc = sample_doc();
        doc.questions.push(e);
        assert!(validate_test(&doc).is_ok());
        let j = Journal::in_memory().unwrap();
        let l = j.start_lesson(LessonMode::Open, None, None, 1_000).unwrap();
        let mk = |name: &str| {
            j.join_lesson(&JoinRequest { lesson_id: l.id.clone(), student_id: None, name: Some(name.into()), code: Some(l.join_code.clone()) }, 1_000)
                .unwrap()
                .participant
        };
        let (ivan, petr) = (mk("Иванов Иван"), mk("Петров Пётр"));
        let w = j.start_work(&l.id, &doc, None, &WorkSettings::default(), None, 10_000).unwrap();

        let a = j.open_attempt(&w, &ivan.id, 11_000).unwrap();
        j.save_answer(&w, &a, "q1", &pick(&["a"]), 12_000).unwrap();
        j.save_answer(&w, &a, "e", &Answer::Text("Утром школа".into()), 12_000).unwrap();
        // пока ученик пишет, оценивать нельзя
        assert!(j.review_answer(&w, &a, "e", Some(1.0), None, 13_000).is_err());
        assert_eq!(j.submit_attempt(&w, &a, 13_000).unwrap(), 1.0);
        let a = j.attempt(&w.id, &ivan.id).unwrap().unwrap();
        assert!(j.pending_review(&w, &a.id).unwrap());

        // границы и шаг
        assert!(j.review_answer(&w, &a, "e", Some(3.5), None, 14_000).is_err());
        assert!(j.review_answer(&w, &a, "e", Some(-1.0), None, 14_000).is_err());
        assert!(j.review_answer(&w, &a, "e", Some(1.3), None, 14_000).is_err());
        assert!(j.review_answer(&w, &a, "q1", Some(1.0), None, 14_000).unwrap_err().to_string().contains("автоматически"));

        // 1 автоматический + 1,5 учителя
        assert_eq!(j.review_answer(&w, &a, "e", Some(1.5), Some(" хорошо "), 14_000).unwrap(), 2.5);
        let r = &j.reviews(&a.id).unwrap()["e"];
        assert_eq!((r.score, r.comment.as_deref()), (1.5, Some("хорошо")));
        assert!(!j.pending_review(&w, &a.id).unwrap());
        assert_eq!(j.attempt(&w.id, &ivan.id).unwrap().unwrap().score, Some(2.5));
        assert_eq!(j.work_progress(&w).unwrap().iter().find(|p| p.participant_id == ivan.id).unwrap().score, Some(2.5));

        // снять оценку
        assert_eq!(j.review_answer(&w, &a, "e", None, None, 15_000).unwrap(), 1.0);
        assert!(j.pending_review(&w, &a.id).unwrap());

        // пустой ответ проверки не требует и оценить его нельзя
        let b = j.open_attempt(&w, &petr.id, 11_000).unwrap();
        j.submit_attempt(&w, &b, 13_000).unwrap();
        let b = j.attempt(&w.id, &petr.id).unwrap().unwrap();
        assert!(!j.pending_review(&w, &b.id).unwrap());
        assert!(j.review_answer(&w, &b, "e", Some(1.0), None, 14_000).unwrap_err().to_string().contains("не ответил"));
    }

    /// Тест с двумя вариантами: В1 — q1 (1 балл), q2 (2 балла); В2 — q3 (1 балл), q4 (1 балл).
    fn variants_doc() -> TestDoc {
        let mut doc = sample_doc_all_types();
        doc.variants = vec![
            Variant { id: "v1".into(), name: "Вариант 1".into(), question_ids: vec!["q1".into(), "q2".into()] },
            Variant { id: "v2".into(), name: "Вариант 2".into(), question_ids: vec!["q3".into(), "q4".into()] },
        ];
        doc
    }

    #[test]
    fn variants_are_normalized_and_validated() {
        let mut doc = variants_doc();
        doc.variants[0].question_ids.push("нет-такого".into());
        doc.variants[1].question_ids.push("q1".into()); // уже в первом
        doc.normalize_variants();
        assert_eq!(doc.variants[0].question_ids, vec!["q1", "q2"]);
        assert_eq!(doc.variants[1].question_ids, vec!["q3", "q4"]);
        // Вопрос без варианта попадает в первый.
        doc.questions.push(Question { id: "q9".into(), ..doc.questions[0].clone() });
        doc.normalize_variants();
        assert_eq!(doc.variants[0].question_ids.last().unwrap(), "q9");
        // Один вариант равносилен «без вариантов».
        doc.variants.truncate(1);
        doc.normalize_variants();
        assert!(doc.variants.is_empty());

        // Пустой вариант и ошибка в вопросе называют вариант.
        let mut empty = variants_doc();
        empty.variants[1].question_ids.clear();
        assert!(validate_test(&empty).unwrap_err().to_string().contains("Вариант 2"));
        let mut broken = variants_doc();
        broken.questions[3].options.pop();
        let err = validate_test(&broken).unwrap_err().to_string();
        assert!(err.contains("Вариант 2, вопрос 2"), "{err}");
    }

    #[test]
    fn variants_circle_random_and_max_scores() {
        let doc = variants_doc();
        assert_eq!(variants_max_score(&doc), 3.0);
        assert_eq!(attempt_max(&doc, Some("v2")), 2.0);

        let j = Journal::in_memory().unwrap();
        let l = j.start_lesson(LessonMode::Open, None, None, 1_000).unwrap();
        let mk = |name: &str| {
            j.join_lesson(&JoinRequest { lesson_id: l.id.clone(), student_id: None, name: Some(name.into()), code: Some(l.join_code.clone()) }, 1_000)
                .unwrap()
                .participant
        };
        let people: Vec<_> = ["Аров А", "Бров Б", "Вров В", "Гров Г"].iter().map(|n| mk(n)).collect();
        let settings = WorkSettings { variant_mode: VariantMode::Circle, ..Default::default() };
        let w = j.start_work(&l.id, &doc, None, &settings, None, 10_000).unwrap();
        assert_eq!((w.max_score, w.question_count), (3.0, 2));

        let attempts: Vec<_> = people.iter().map(|p| j.open_attempt(&w, &p.id, 11_000).unwrap()).collect();
        let got: Vec<_> = attempts.iter().map(|a| a.variant.clone().unwrap()).collect();
        assert_eq!(got, vec!["v1", "v2", "v1", "v2"], "по кругу");
        assert_eq!(attempts[0].question_order, vec!["q1", "q2"]);
        assert_eq!(attempts[1].question_order, vec!["q3", "q4"]);
        // Повторное открытие — тот же вариант.
        assert_eq!(j.open_attempt(&w, &people[1].id, 12_000).unwrap().variant.as_deref(), Some("v2"));
        // Вопрос чужого варианта принять нельзя.
        assert!(j.save_answer(&w, &attempts[1], "q1", &pick(&["a"]), 12_000).is_err());
        // Вопрос чужого варианта принять нельзя: его нет в порядке ученика — ответ на него не засчитается.
        let a2 = &attempts[1];
        j.save_answer(&w, a2, "q3", &Answer::Text("1/2".into()), 12_000).unwrap();
        j.save_answer(&w, a2, "q4", &pick(&["t"]), 12_000).unwrap();
        assert_eq!(j.submit_attempt(&w, a2, 13_000).unwrap(), 2.0);
        // Максимум и оценка — по варианту ученика: 2 из 2 баллов — пятёрка.
        let progress = j.work_progress(&w).unwrap();
        let p = progress.iter().find(|p| p.participant_id == people[1].id).unwrap();
        assert_eq!((p.max_score, p.grade, p.variant.as_deref()), (2.0, Some(5), Some("Вариант 2")));
        let a1 = j.attempt(&w.id, &people[0].id).unwrap().unwrap();
        let p1 = progress.iter().find(|p| p.participant_id == people[0].id).unwrap();
        assert_eq!((p1.max_score, a1.variant.as_deref()), (3.0, Some("v1")));

        // Без режима «разные варианты» все получают первый.
        let (j2, w2, pid2) = {
            let j = Journal::in_memory().unwrap();
            let l = j.start_lesson(LessonMode::Open, None, None, 1_000).unwrap();
            let p = j
                .join_lesson(&JoinRequest { lesson_id: l.id.clone(), student_id: None, name: Some("Иванов Иван".into()), code: Some(l.join_code.clone()) }, 1_000)
                .unwrap()
                .participant;
            let w = j.start_work(&l.id, &doc, None, &WorkSettings::default(), None, 10_000).unwrap();
            (j, w, p.id)
        };
        assert_eq!(j2.open_attempt(&w2, &pid2, 11_000).unwrap().variant.as_deref(), Some("v1"));
    }

    #[test]
    fn items_that_look_the_same_are_interchangeable() {
        let mut m = matching_question();
        m.data = serde_json::json!({
            "pairs": [
                { "id": "a", "left": "2", "right": "чётное" },
                { "id": "b", "left": "4", "right": "чётное " },
                { "id": "c", "left": "3", "right": "нечётное" }
            ],
            "extras": [{ "id": "x", "text": "дробное" }]
        });
        let results = |m: &Question, pairs: &[(&str, &str)]| matching_results(&MatchingData::of(m), &map(pairs)).into_values().collect::<Vec<_>>();
        assert_eq!(results(&m, &[("a", "b"), ("b", "a"), ("c", "c")]), [true, true, true]);
        assert_eq!(results(&m, &[("a", "b"), ("b", "c"), ("c", "a")]), [true, false, false]);
        assert_eq!(results(&m, &[("a", "x"), ("c", "c")]), [false, false, true]);
        assert_eq!(grade_question(&m, &map(&[("a", "b"), ("b", "a"), ("c", "c")])), m.points);

        // Одинаковые левые: любой из двух ответов на своём месте, но не один и тот же дважды.
        m.data = serde_json::json!({ "pairs": [
            { "id": "a", "left": "корень x²=4", "right": "2" }, { "id": "b", "left": "корень x²=4", "right": "−2" }
        ] });
        assert_eq!(results(&m, &[("a", "b"), ("b", "a")]), [true, true]);
        assert_eq!(results(&m, &[("a", "b"), ("b", "b")]), [true, false]);

        let mut o = matching_question();
        o.kind = "ordering".into();
        o.data = serde_json::json!({ "items": [{ "id": "1", "text": "ма" }, { "id": "2", "text": "ма" }, { "id": "3", "text": "!" }] });
        assert_eq!(grade_question(&o, &pick(&["2", "1", "3"])), o.points);
        assert_eq!(grade_question(&o, &pick(&["1", "3", "2"])), 0.0);
        assert_eq!(grade_question(&o, &pick(&["1", "2"])), 0.0);

        // Разные картинки с одинаковой подписью — разные элементы.
        o.data = serde_json::json!({ "items": [{ "id": "1", "text": "", "imageId": "i1" }, { "id": "2", "text": "", "imageId": "i2" }] });
        assert_eq!(grade_question(&o, &pick(&["2", "1"])), 0.0);
    }

    #[test]
    fn new_work_never_shows_the_key_before_its_end() {
        let sent: WorkSettings = serde_json::from_value(serde_json::json!({ "showCorrect": true, "reviewAfterEnd": false })).unwrap();
        let s = sent.for_launch();
        assert!(s.show_correct && s.review_after_end);
    }

    #[test]
    fn exact_notation_is_graded() {
        let mut q = matching_question();
        q.kind = "short".into();
        q.data = serde_json::json!({ "answers": ["1/2"], "numeric": true, "tolerance": 1.0, "exact": true });
        let grade = |q: &Question, s: &str| grade_question(q, &Answer::Text(s.into()));
        assert_eq!((grade(&q, "1 / 2"), grade(&q, "2/4"), grade(&q, "0,5")), (q.points, 0.0, 0.0));
        assert_eq!(public_data(&q, &HashMap::new())["numeric"], false, "цифровая клавиатура не навязывается");
        q.data["answers"] = serde_json::json!(["1 мая"]);
        assert_eq!(question_problem(&q), None, "запись не обязана быть числом");
        // Посторонний тип не отбрасывает ответы.
        q.data = serde_json::json!({ "answers": ["1/2"], "exact": "да" });
        assert_eq!((grade(&q, "0,5"), grade(&q, "2/4")), (q.points, 0.0));
    }

    #[test]
    fn threshold_is_reached_exactly() {
        let scale = GradeScale { five: 90.0, four: 58.0, three: 40.0 };
        assert_eq!(scale.grade(100.0 * 14.5 / 25.0), 4);
        assert_eq!(scale.grade(57.99), 3);
    }

    #[test]
    fn matching_key_names_the_right_part_not_used_yet() {
        let d: MatchingData = serde_json::from_value(serde_json::json!({
            "pairs": [{ "id": "a", "left": "корень", "right": "2" }, { "id": "b", "left": "корень", "right": "−2" }],
            "extras": [{ "id": "x", "text": "5" }]
        }))
        .unwrap();
        let (results, key) = matching_outcome(&d, &map(&[("a", "b"), ("b", "x")]));
        assert_eq!(results.into_values().collect::<Vec<_>>(), [true, false]);
        assert_eq!(key.into_values().collect::<Vec<_>>(), ["b", "a"]);
    }

    #[test]
    fn ordering_is_never_shown_already_solved() {
        let mut q = matching_question();
        q.kind = "ordering".into();
        q.data = serde_json::json!({ "items": [{ "id": "1", "text": "ма" }, { "id": "2", "text": "ма" }, { "id": "3", "text": "!" }] });
        for _ in 0..300 {
            assert_eq!(grade_question(&q, &Answer::Choice(shown_order(&q, true))), 0.0);
        }
    }

    #[test]
    fn new_lesson_code_lets_in_and_the_old_one_does_not() {
        let (j, w, _) = setup(WorkSettings::default());
        let old = j.active_lesson().unwrap().unwrap().join_code;
        let code = j.new_lesson_code().unwrap();
        let lesson = j.active_lesson().unwrap().unwrap();
        assert!(matches!(j.code_target(&lesson, Some(&code)).unwrap(), Some(CodeTarget::Lesson)));
        assert!(j.code_target(&lesson, Some(&old)).unwrap().is_none());
        assert_ne!(code, w.join_code);
    }

    /// «Раздать»: урок и работа начинаются вместе или не начинаются.
    #[test]
    fn failed_launch_leaves_no_empty_lesson() {
        let j = Journal::in_memory().unwrap();
        let launch: AppResult<Work> = j.atomic(|| {
            let l = j.start_lesson(LessonMode::Open, None, None, 1_000)?;
            j.start_work(&l.id, &sample_doc(), None, &WorkSettings { timer_minutes: Some(0), ..Default::default() }, None, 1_000)
        });
        assert!(launch.is_err());
        assert!(j.active_lesson().unwrap().is_none());
    }
}
