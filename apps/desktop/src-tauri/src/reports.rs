//! Разбор результатов: попытка ученика по вопросам и сводка по работе.

use crate::answer::Answer;
use crate::answer_check::normalize_text;
use crate::error::AppResult;
use crate::journal::{sort_key, Journal};
use crate::scores::{check, Checked};
use crate::test_file::{Question, TestDoc};
use crate::works::{matching_outcome, attempt_max, percent, public_data, Attempt, AttemptStatus, ClozeData, MatchingData, OrderingData, ResultsPolicy,
    Review, ShortData, Work,
};
use serde::Serialize;
use std::collections::HashSet;

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OptionReport {
    pub id: String,
    pub text: String,
    pub image_id: Option<String>,
    pub chosen: bool,
    /// Правильный ли вариант; None — скрыто от ученика.
    pub correct: Option<bool>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct QuestionReport {
    /// Номер вопроса в порядке, в котором его видел ученик.
    pub number: u32,
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub text: String,
    pub image_id: Option<String>,
    pub points: f64,
    pub earned: f64,
    pub answered: bool,
    /// Полный балл. Развёрнутый ответ с частью баллов — не «верно»: `earned` больше нуля, а это поле false.
    pub is_correct: bool,
    /// Ответ ученика как есть; None — без ответа.
    pub given: Option<Answer>,
    /// Верный ответ для типов без вариантов (краткий ответ — список допустимых записей).
    /// None — скрыт от ученика или у типа есть варианты (там правильность — в `options`).
    pub key: Option<serde_json::Value>,
    /// Состав вопроса, как его видел ученик (соответствие, порядок); None — у типа есть варианты.
    pub parts: Option<serde_json::Value>,
    /// Оценка учителя за развёрнутый ответ.
    pub review: Option<Review>,
    /// Развёрнутый ответ ждёт проверки.
    pub pending: bool,
    pub options: Vec<OptionReport>,
}

/// Пометка «До «4» не хватило …» — считается на сервере, текст собирает телефон.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NextGrade {
    /// Оценка, до которой не хватило.
    pub grade: u8,
    /// Не хватило баллов до порога этой оценки.
    pub missing_points: f64,
    /// Если все вопросы работы по 1 баллу — сколько правильных ответов не хватило.
    pub missing_answers: Option<u32>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AttemptReport {
    pub activity: crate::activity::ActivitySummary,
    /// Сколько раз учитель напоминал ученику («Проснись!») за урок.
    pub warnings: u32,
    pub work_id: String,
    pub title: String,
    pub name: String,
    pub status: AttemptStatus,
    pub score: f64,
    pub max_score: f64,
    /// Название варианта теста; None — у теста один вариант.
    pub variant: Option<String>,
    pub percent: f64,
    pub grade: u8,
    /// Есть развёрнутые ответы, которые учитель ещё не оценил.
    pub pending_review: bool,
    /// Сколько вопросов отвечено верно; заполняется даже без разбора.
    pub right: u32,
    /// Сколько вопросов в попытке; заполняется даже без разбора.
    pub total: u32,
    /// Сколько не хватило до следующей оценки; None — оценка максимальная.
    pub next_grade: Option<NextGrade>,
    /// Подробный разбор; пустой, если учитель его не включил: без него телефон
    /// не получает ни текстов вопросов, ни своих ответов — только балл и счёт.
    pub questions: Vec<QuestionReport>,
    /// Разбор будет, но позже: работа ещё идёт. Заполняется для телефона.
    pub review_later: bool,
    /// Ответы, пришедшие после конца работы; заполняется только для учителя.
    pub late: Vec<LateReport>,
    /// Уходы и обрывы связи эпизодами; заполняется только для учителя.
    pub watch: Option<crate::episodes::Watch>,
    /// Сколько напоминаний телефон показал — только учителю.
    pub warnings_shown: Option<u32>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LateReport {
    pub question: QuestionReport,
    pub received_at: u64,
    /// К этому моменту ученик уже открывал разбор с верными ответами.
    pub after_report: bool,
    /// К этому моменту разбор этой работы уже открывал кто-то из класса.
    pub after_class_report: bool,
    /// С телефона, с которого ученика сбросили.
    pub old_phone: bool,
    /// Какой телефон прислал: по нему учитель решает, если ответов на вопрос несколько.
    pub sender_id: String,
    /// Через сколько после конца попытки пришёл ответ.
    pub delay_ms: u64,
    /// Решение учителя в прежней версии; у новых — None, в балл не входит.
    pub accepted: Option<bool>,
}

/// Отчёт о попытке. `reveal_correct` — включён ли разбор по вопросам:
/// true — полный разбор с правильными ответами, false — только балл и счёт верных.
pub fn attempt_report(
    journal: &Journal,
    work: &Work,
    attempt: &Attempt,
    name: &str,
    reveal_correct: bool,
) -> AppResult<AttemptReport> {
    // Соединение не отпускаем: ответы, оценки и балл должны быть из одного состояния журнала.
    let _held = journal.conn();
    let doc = journal.work_doc(&work.id)?;
    let answers = journal.answers(&attempt.id)?;
    let reviews = journal.reviews(&attempt.id)?;
    let scores = journal.attempt_scores(&doc, &attempt.id)?;
    let questions: Vec<QuestionReport> = attempt
        .question_order
        .iter()
        .filter_map(|qid| doc.questions.iter().find(|q| &q.id == qid))
        .enumerate()
        .map(|(i, q)| {
            let given = answers.get(&q.id).filter(|a| !a.is_empty()).cloned();
            let review = reviews.get(&q.id).filter(|_| q.kind == "essay").cloned();
            let checked = scores.checked.get(&q.id).cloned().unwrap_or_default();
            question_report(q, i as u32 + 1, attempt, given, checked, review, reveal_correct)
        })
        .collect();
    let score = scores.total;
    let pending_review = questions.iter().any(|q| q.pending);
    let max_score = attempt_max(&doc, attempt.variant.as_deref());
    let pct = percent(score, max_score);
    let grade = work.settings.grade_scale.grade(pct);
    let right = questions.iter().filter(|q| q.is_correct).count() as u32;
    Ok(AttemptReport {
        review_later: false,
        activity: journal.activity_summary(attempt, work, crate::now_ms())?,
        warnings: journal.participant(&attempt.participant_id)?.map_or(0, |p| p.warnings),
        work_id: work.id.clone(),
        title: work.title.clone(),
        name: name.to_string(),
        status: attempt.status,
        score,
        max_score,
        variant: attempt.variant.as_ref().and_then(|id| doc.variants.iter().find(|v| &v.id == id)).map(|v| v.name.clone()),
        percent: pct,
        grade,
        pending_review,
        right,
        total: questions.len() as u32,
        next_grade: next_grade(work, grade, score, max_score, &questions),
        // Без разбора телефон не получает ни текстов вопросов, ни своих ответов.
        questions: if reveal_correct { questions } else { Vec::new() },
        late: Vec::new(),
        watch: None,
        warnings_shown: None,
    })
}

/// Один вопрос разбора: ответ, баллы за него и, если можно, верный ответ.
fn question_report(
    q: &Question,
    number: u32,
    attempt: &Attempt,
    given: Option<Answer>,
    checked: Checked,
    review: Option<Review>,
    reveal_correct: bool,
) -> QuestionReport {
    let earned = match (&review, q.kind.as_str()) {
        (Some(r), "essay") => r.score.min(q.points),
        _ => checked.earned,
    };
    let mut key = if reveal_correct { answer_key(q) } else { None };
    if let (Some(k), "matching", Some(a)) = (&mut key, q.kind.as_str(), &given) {
        let (results, right) = matching_outcome(&MatchingData::of(q), a);
        // Старые попытки проверены по id — для них верная часть своя у каждой пары.
        if results == checked.parts {
            *k = serde_json::json!(right);
        }
    }
    let order = attempt.option_order.get(&q.id);
    let options = match order {
        Some(ids) => ids.iter().filter_map(|id| q.options.iter().find(|o| &o.id == id)).collect(),
        None => q.options.iter().collect::<Vec<_>>(),
    };
    QuestionReport {
        number,
        id: q.id.clone(),
        kind: q.kind.clone(),
        text: q.text.clone(),
        image_id: q.image_id.clone(),
        points: q.points,
        earned,
        answered: given.is_some(),
        is_correct: earned > 0.0 && (q.kind != "essay" || earned >= q.points),
        review: review.clone(),
        pending: q.kind == "essay" && given.is_some() && review.is_none(),
        given: given.clone(),
        key,
        parts: matches!(q.kind.as_str(), "matching" | "ordering" | "cloze").then(|| {
            let mut parts = public_data(q, &attempt.option_order);
            // Какие пропуски и пары верны — только если учитель показывает правильные ответы.
            if reveal_correct && q.kind != "ordering" && (given.is_none() || !checked.parts.is_empty()) {
                let results: serde_json::Map<String, serde_json::Value> = match q.kind.as_str() {
                    "matching" => MatchingData::of(q).pairs.into_iter().map(|p| p.id).collect::<Vec<_>>(),
                    _ => ClozeData::of(q).ordered().into_iter().map(|g| g.id.clone()).collect(),
                }
                .into_iter()
                .map(|id| {
                    let right = checked.parts.get(&id).copied().unwrap_or(false);
                    (id, right.into())
                })
                .collect();
                parts["results"] = serde_json::Value::Object(results);
            }
            parts
        }),
        options: options
            .into_iter()
            .map(|o| OptionReport {
                id: o.id.clone(),
                text: o.text.clone(),
                image_id: o.image_id.clone(),
                chosen: given.as_ref().is_some_and(|g| g.choice().contains(&o.id)),
                correct: reveal_correct.then_some(o.correct),
            })
            .collect(),
    }
}

/// Ответы, пришедшие после конца работы, — только для учителя: здесь верные ответы.
pub fn late_reports(journal: &Journal, work: &Work, attempt: &Attempt) -> AppResult<Vec<LateReport>> {
    let doc = journal.work_doc(&work.id)?;
    let scores = journal.attempt_scores(&doc, &attempt.id)?;
    let reviews = journal.reviews(&attempt.id)?;
    let mut list: Vec<LateReport> = journal
        .late_answers(&attempt.id)?
        .into_iter()
        .filter_map(|late| {
            let q = doc.questions.iter().find(|q| q.id == late.question_id)?;
            let number = attempt.question_order.iter().position(|id| id == &q.id)? as u32 + 1;
            // Засчитанный уже в балле — показываем записанное.
            let checked = scores.checked.get(&q.id).filter(|_| late.accepted == Some(true)).cloned();
            let checked = checked.unwrap_or_else(|| check(q, &late.answer));
            // Засчитанный развёрнутый ответ уже мог получить балл; отклонённый проверки не ждёт.
            let review = reviews.get(&q.id).filter(|_| late.accepted == Some(true)).cloned();
            let mut question = question_report(q, number, attempt, Some(late.answer), checked, review, true);
            question.pending &= late.accepted == Some(true);
            Some(LateReport {
                question,
                received_at: late.received_at,
                after_report: late.after_report,
                after_class_report: late.after_class_report,
                old_phone: late.old_phone,
                sender_id: late.sender_id,
                delay_ms: late.received_at.saturating_sub(attempt.submitted_at.unwrap_or(late.received_at)),
                accepted: late.accepted,
            })
        })
        .collect();
    list.sort_by_key(|l| l.question.number);
    Ok(list)
}

/// Сколько не хватило до следующей оценки. Все вопросы по 1 баллу — считаем
/// правильными ответами (как в примере «До „4“ не хватило 2 правильных ответа»),
/// иначе — баллами. Оценка «5» — подсказки нет.
fn next_grade(work: &Work, grade: u8, score: f64, max_score: f64, questions: &[QuestionReport]) -> Option<NextGrade> {
    if max_score <= 0.0 {
        return None;
    }
    let scale = work.settings.grade_scale;
    let (next, threshold) = match grade {
        2 => (3u8, scale.three),
        3 => (4, scale.four),
        4 => (5, scale.five),
        _ => return None,
    };
    let missing = threshold / 100.0 * max_score - score;
    if missing <= 0.0 {
        return None;
    }
    let missing_answers = (questions.iter().all(|q| q.points == 1.0)).then(|| missing.ceil() as u32);
    Some(NextGrade { grade: next, missing_points: missing, missing_answers })
}

/// Верный ответ вопроса без вариантов — для разбора.
fn answer_key(q: &Question) -> Option<serde_json::Value> {
    match q.kind.as_str() {
        "short" => {
            let answers: Vec<String> = ShortData::of(q).answers.into_iter().filter(|a| !a.trim().is_empty()).collect();
            Some(serde_json::json!(answers))
        }
        "matching" => {
            let key: serde_json::Map<String, serde_json::Value> = MatchingData::of(q)
                .pairs
                .into_iter()
                .map(|p| (p.id.clone(), serde_json::Value::String(p.id)))
                .collect();
            Some(serde_json::Value::Object(key))
        }
        "ordering" => {
            let ids: Vec<String> = OrderingData::of(q).items.into_iter().map(|i| i.id).collect();
            Some(serde_json::json!(ids))
        }
        "cloze" => {
            let d = ClozeData::of(q);
            let mut key = serde_json::Map::new();
            for g in d.ordered() {
                let text = if g.kind == "select" {
                    g.options.iter().find(|o| Some(&o.id) == g.correct.as_ref()).map(|o| o.text.clone()).unwrap_or_default()
                } else {
                    g.answers.iter().filter(|a| !a.trim().is_empty()).cloned().collect::<Vec<_>>().join(" · ")
                };
                key.insert(g.id.clone(), serde_json::Value::String(text));
            }
            Some(serde_json::Value::Object(key))
        }
        _ => None,
    }
}

/// Может ли ученик уже видеть свой результат. Пока работа идёт — никогда: входя под разными именами,
/// по баллу можно подобрать верные ответы.
pub fn results_available(work: &Work, attempt: &Attempt) -> bool {
    attempt.status != AttemptStatus::InProgress
        && work.ended_at.is_some()
        && match work.settings.results {
            ResultsPolicy::Immediate => true,
            ResultsPolicy::Manual => work.results_released_at.is_some(),
            ResultsPolicy::Never => false,
        }
}

/// Можно ли уже отдать телефону разбор с верными ответами. Пока идёт эта работа (или другая
/// с теми же вопросами), ключ не уходит: иначе его получит любой, кто сдаст пустую работу под чужим именем.
pub fn review_open(journal: &Journal, work: &Work) -> AppResult<bool> {
    if !work.settings.show_correct || (work.settings.review_after_end && work.ended_at.is_none()) {
        return Ok(false);
    }
    let mut own: Option<HashSet<String>> = None;
    for other in journal.running_works(&work.lesson_id)? {
        // Ждём, если этого просит любая из двух работ: разбор «сразу» выдал бы ключ и той, что ещё идёт.
        if other.id == work.id || !(work.settings.review_after_end || other.settings.review_after_end) {
            continue;
        }
        let own = match &mut own {
            Some(own) => own,
            empty => empty.insert(question_marks(&*journal.work_doc(&work.id)?)),
        };
        if !question_marks(&*journal.work_doc(&other.id)?).is_disjoint(own) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Приметы вопросов теста: id и содержимое. Своего номера у теста нет, а у копии (через Excel, дублированием)
/// id другие, поэтому вопрос узнаётся и по виду, тексту и вариантам. Картинки не сравниваются:
/// вопросы, где кроме них ничего нет, считаются одинаковыми — разбор лучше задержать, чем выдать ключ.
fn question_marks(doc: &TestDoc) -> HashSet<String> {
    fn texts(v: &serde_json::Value, out: &mut Vec<String>) {
        match v {
            serde_json::Value::Object(map) => {
                for (k, x) in map {
                    match x.as_str() {
                        Some(s) if matches!(k.as_str(), "text" | "left" | "right" | "passage") => out.push(plain(s)),
                        _ => texts(x, out),
                    }
                }
            }
            serde_json::Value::Array(items) => items.iter().for_each(|x| texts(x, out)),
            _ => {}
        }
    }
    /// Без регистра, пробелов и меток пропусков.
    fn plain(s: &str) -> String {
        let mut s = crate::answer_check::visible_text(s).to_lowercase();
        for id in crate::answer_check::passage_gap_ids(&s) {
            s = s.replace(&format!("{{{{{id}}}}}"), "_");
        }
        s.split_whitespace().collect()
    }
    doc.questions
        .iter()
        .flat_map(|q| {
            let mut parts: Vec<String> = q.options.iter().map(|o| plain(&o.text)).collect();
            texts(&q.data, &mut parts);
            parts.sort();
            [format!("id {}", q.id), format!("{}\n{}\n{}", q.kind, plain(&q.text), parts.join("\n"))]
        })
        .collect()
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OptionStat {
    pub id: String,
    pub text: String,
    pub correct: bool,
    /// Сколько учеников выбрали этот вариант.
    pub chosen: u32,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WrongAnswer {
    /// Как написал первый ученик с таким ответом.
    pub text: String,
    pub count: u32,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct QuestionStat {
    /// Номер в исходном тесте.
    pub number: u32,
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub text: String,
    pub points: f64,
    /// Сколько учеников открыли работу.
    pub attempts: u32,
    pub answered: u32,
    pub correct: u32,
    pub options: Vec<OptionStat>,
    /// Самые частые неверные текстовые ответы (не больше 5); у вопросов с вариантами пусто.
    pub wrong_answers: Vec<WrongAnswer>,
    /// Развёрнутый ответ: сколько ответов оценено учителем и средний балл.
    pub reviewed: u32,
    pub avg_score: Option<f64>,
    /// Сдано, но ещё не оценено. Ответы тех, кто пишет, сюда не входят.
    pub waiting: u32,
}

/// Сводка по вопросам: сколько ответили верно, какие варианты выбирали.
pub fn question_stats(journal: &Journal, work: &Work) -> AppResult<Vec<QuestionStat>> {
    let doc = journal.work_doc(&work.id)?;
    let attempts = journal.attempts(&work.id)?;
    let all_answers = attempts
        .iter()
        .map(|a| journal.answers(&a.id))
        .collect::<AppResult<Vec<_>>>()?;
    let all_reviews = attempts
        .iter()
        .map(|a| journal.reviews(&a.id))
        .collect::<AppResult<Vec<_>>>()?;

    let all_scores = attempts
        .iter()
        .map(|a| Ok(journal.attempt_scores(&doc, &a.id)?.checked))
        .collect::<AppResult<Vec<_>>>()?;
    let unchecked = Checked::default();

    Ok(doc
        .questions
        .iter()
        .enumerate()
        .map(|(i, q)| {
            let given: Vec<(&Answer, &Checked)> = all_answers
                .iter()
                .zip(&all_scores)
                .filter_map(|(a, s)| Some((a.get(&q.id)?, s.get(&q.id).unwrap_or(&unchecked))))
                .collect();
            let essay = q.kind == "essay";
            let scores: Vec<f64> = if essay {
                all_reviews.iter().filter_map(|r| r.get(&q.id)).map(|r| r.score.min(q.points)).collect()
            } else {
                Vec::new()
            };
            QuestionStat {
                number: i as u32 + 1,
                id: q.id.clone(),
                kind: q.kind.clone(),
                text: q.text.clone(),
                points: q.points,
                attempts: attempts.iter().filter(|a| a.question_order.contains(&q.id)).count() as u32,
                answered: given.len() as u32,
                correct: if essay {
                    scores.iter().filter(|s| **s >= q.points).count() as u32
                } else {
                    given.iter().filter(|(_, c)| c.earned > 0.0).count() as u32
                },
                reviewed: scores.len() as u32,
                waiting: if essay {
                    let done = attempts.iter().zip(all_answers.iter().zip(&all_reviews)).filter(|(a, _)| a.status != AttemptStatus::InProgress);
                    done.filter(|(_, (given, reviews))| given.contains_key(&q.id) && !reviews.contains_key(&q.id)).count() as u32
                } else {
                    0
                },
                avg_score: (!scores.is_empty()).then(|| scores.iter().sum::<f64>() / scores.len() as f64),
                options: q
                    .options
                    .iter()
                    .map(|o| OptionStat {
                        id: o.id.clone(),
                        text: o.text.clone(),
                        correct: o.correct,
                        chosen: given.iter().filter(|(a, _)| a.choice().contains(&o.id)).count() as u32,
                    })
                    .collect(),
                wrong_answers: wrong_answers(q, &given),
            }
        })
        .collect())
}

/// Самые частые неверные ответы: одинаковые считаются вместе.
/// Краткий ответ — текст (без учёта регистра), соответствие — неверные пары, порядок — расстановка целиком.
fn wrong_answers(q: &Question, answers: &[(&Answer, &Checked)]) -> Vec<WrongAnswer> {
    let mut groups: Vec<(String, WrongAnswer)> = Vec::new();
    let mut add = |key: String, text: String| match groups.iter_mut().find(|(k, _)| *k == key) {
        Some((_, g)) => g.count += 1,
        None => groups.push((key, WrongAnswer { text, count: 1 })),
    };
    for (a, checked) in answers.iter().filter(|(_, c)| c.earned == 0.0) {
        match q.kind.as_str() {
            "short" => {
                let key = normalize_text(a.text());
                if !key.is_empty() {
                    add(key, a.text().trim().to_string());
                }
            }
            "matching" => {
                let d = MatchingData::of(q);
                let rights = d.rights();
                if let Answer::Map(m) = a {
                    for p in &d.pairs {
                        let chosen = m.get(&p.id).map(String::as_str).unwrap_or("");
                        if chosen.is_empty() || checked.parts.get(&p.id) == Some(&true) {
                            continue;
                        }
                        if let Some(r) = rights.iter().find(|r| r.id == chosen) {
                            // Одинаковые на вид пары — одна ошибка.
                            add(format!("{:?}→{:?}", (&p.left, &p.left_image_id), (&r.text, &r.image_id)), format!("{} → {}", p.left, r.text));
                        }
                    }
                }
            }
            "cloze" => {
                let d = ClozeData::of(q);
                if let Answer::Map(m) = a {
                    for (n, g) in d.ordered().into_iter().enumerate() {
                        let v = m.get(&g.id).map(String::as_str).unwrap_or("");
                        if v.trim().is_empty() {
                            continue;
                        }
                        let right = checked.parts.get(&g.id).copied().unwrap_or(false);
                        let shown = if g.kind == "select" {
                            g.options.iter().find(|o| o.id == v).map(|o| o.text.clone()).unwrap_or_default()
                        } else {
                            v.trim().to_string()
                        };
                        if !right && !shown.is_empty() {
                            add(format!("{}:{}", g.id, normalize_text(&shown)), format!("Пропуск {}: {}", n + 1, shown));
                        }
                    }
                }
            }
            "ordering" => {
                let items = OrderingData::of(q).items;
                let nums: Vec<String> = a
                    .choice()
                    .iter()
                    .filter_map(|id| items.iter().position(|i| &i.id == id))
                    .map(|n| (n + 1).to_string())
                    .collect();
                if !nums.is_empty() {
                    let text = nums.join(", ");
                    add(text.clone(), text);
                }
            }
            _ => {}
        }
    }
    let mut list: Vec<WrongAnswer> = groups.into_iter().map(|(_, g)| g).collect();
    list.sort_by_key(|a| std::cmp::Reverse(a.count));
    list.truncate(5);
    list
}

/// Один развёрнутый ответ в очереди проверки.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReviewItem {
    pub participant_id: String,
    pub name: String,
    pub question_id: String,
    /// Номер вопроса в исходном тесте.
    pub number: u32,
    pub question_text: String,
    pub points: f64,
    pub answer: String,
    pub review: Option<Review>,
}

/// Очередь проверки: сданные развёрнутые ответы работы — по вопросам, ученики по алфавиту.
pub fn review_queue(journal: &Journal, work: &Work) -> AppResult<Vec<ReviewItem>> {
    let doc = journal.work_doc(&work.id)?;
    let mut items = Vec::new();
    for attempt in journal.attempts(&work.id)? {
        if attempt.status == AttemptStatus::InProgress {
            continue;
        }
        let Some(p) = journal.participant(&attempt.participant_id)? else { continue };
        let answers = journal.answers(&attempt.id)?;
        let reviews = journal.reviews(&attempt.id)?;
        for (i, q) in doc.questions.iter().enumerate().filter(|(_, q)| q.kind == "essay") {
            let Some(a) = answers.get(&q.id).filter(|a| !a.is_empty()) else { continue };
            items.push(ReviewItem {
                participant_id: p.id.clone(),
                name: p.name.clone(),
                question_id: q.id.clone(),
                number: i as u32 + 1,
                question_text: q.text.clone(),
                points: q.points,
                answer: a.text().to_string(),
                review: reviews.get(&q.id).cloned(),
            });
        }
    }
    items.sort_by(|a, b| a.number.cmp(&b.number).then_with(|| sort_key(&a.name).cmp(&sort_key(&b.name))));
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::works::tests::{setup, setup_all_types};
    use crate::works::WorkSettings;

    use crate::works::tests::pick;

    #[test]
    fn report_without_review_hides_questions_and_shows_hint() {
        let (j, w, pid) = setup(WorkSettings::default());
        let a = j.open_attempt(&w, &pid, 11_000).unwrap();
        j.save_answer(&w, &a, "q1", &pick(&["a"]), 12_000).unwrap();
        j.save_answer(&w, &a, "q2", &pick(&["d"]), 12_000).unwrap();
        j.submit_attempt(&w, &a, 13_000).unwrap();
        let a = j.attempt(&w.id, &pid).unwrap().unwrap();

        // Разбор выключен: никаких текстов вопросов и своих ответов — только балл и счёт.
        let r = attempt_report(&j, &w, &a, "Иванов Иван", false).unwrap();
        assert_eq!((r.score, r.max_score, r.grade), (1.0, 3.0, 2));
        assert_eq!(r.right, 1);
        assert!(r.questions.is_empty());
        // До «3» (порог 50% от 3 баллов = 1,5) не хватило 0,5 балла; вопросы по 1 и 2 балла — без счёта ответов.
        let hint = r.next_grade.as_ref().unwrap();
        assert_eq!((hint.grade, hint.missing_points), (3, 0.5));
        assert_eq!(hint.missing_answers, None);

        // Разбор включён: полный разбор с правильными вариантами.
        let full = attempt_report(&j, &w, &a, "Иванов Иван", true).unwrap();
        assert_eq!(full.questions.len(), 2);
        assert!(full.questions[0].is_correct);
        assert!(!full.questions[1].is_correct);
        assert!(full.questions[1].answered);
        let q2 = &full.questions[1];
        assert_eq!(q2.options.iter().filter(|o| o.correct == Some(true)).count(), 2);
        assert!(full.questions[0].options.iter().find(|o| o.id == "a").unwrap().chosen);
    }

    #[test]
    fn hint_counts_answers_when_every_question_is_one_point() {
        use crate::lessons::{JoinRequest, LessonMode};
        // Все вопросы работы — по 1 баллу, максимум 2 балла: «3» начинается с 50% = 1 балл.
        let mut doc = crate::works::tests::sample_doc();
        doc.questions.iter_mut().for_each(|q| q.points = 1.0);
        doc.questions.truncate(2);
        let j = Journal::in_memory().unwrap();
        let l = j.start_lesson(LessonMode::Open, None, None, 1_000).unwrap();
        let p = j
            .join_lesson(
                &JoinRequest { lesson_id: l.id.clone(), student_id: None, name: Some("Иванов Иван".into()), code: Some(l.join_code.clone()) },
                1_000,
            )
            .unwrap()
            .participant;
        let w = j.start_work(&l.id, &doc, None, &WorkSettings::default(), None, 10_000).unwrap();
        let a = j.open_attempt(&w, &p.id, 11_000).unwrap();
        j.submit_attempt(&w, &a, 13_000).unwrap(); // 0 баллов
        let a = j.attempt(&w.id, &p.id).unwrap().unwrap();

        let r = attempt_report(&j, &w, &a, "Иванов Иван", false).unwrap();
        let hint = r.next_grade.as_ref().unwrap();
        assert_eq!((hint.grade, hint.missing_points), (3, 1.0));
        assert_eq!(hint.missing_answers, Some(1), "не хватило 1 правильного ответа");
    }

    #[test]
    fn availability_follows_policy() {
        for (policy, released, expected) in [
            (ResultsPolicy::Immediate, false, true),
            (ResultsPolicy::Manual, false, false),
            (ResultsPolicy::Manual, true, true),
            (ResultsPolicy::Never, true, false),
        ] {
            let (j, w, pid) = setup(WorkSettings { results: policy, ..Default::default() });
            let a = j.open_attempt(&w, &pid, 11_000).unwrap();
            assert!(!results_available(&w, &a), "пока работа не сдана — никогда");
            j.submit_attempt(&w, &a, 12_000).unwrap();
            if released {
                j.release_results(&w.id, 13_000).unwrap();
            }
            let w = j.work(&w.id).unwrap().unwrap();
            let a = j.attempt(&w.id, &pid).unwrap().unwrap();
            assert!(!results_available(&w, &a), "пока работа идёт — никогда: {policy:?} released={released}");
            j.end_work(&w.id, 14_000).unwrap();
            let w = j.work(&w.id).unwrap().unwrap();
            assert_eq!(results_available(&w, &a), expected, "{policy:?} released={released}");
        }
    }

    #[test]
    fn stats_count_correct_and_choices() {
        let (j, w, pid) = setup(WorkSettings::default());
        let a = j.open_attempt(&w, &pid, 11_000).unwrap();
        j.save_answer(&w, &a, "q1", &pick(&["b"]), 12_000).unwrap();
        let stats = question_stats(&j, &w).unwrap();
        assert_eq!((stats[0].attempts, stats[0].answered, stats[0].correct), (1, 1, 0));
        assert_eq!(stats[0].options.iter().find(|o| o.id == "b").unwrap().chosen, 1);
        assert_eq!(stats[1].answered, 0);
    }

    #[test]
    fn short_answer_report_and_stats() {
        let (j, w, pid) = setup_all_types(WorkSettings::default());
        let a = j.open_attempt(&w, &pid, 11_000).unwrap();
        j.save_answer(&w, &a, "q3", &Answer::Text("0,25".into()), 12_000).unwrap();
        j.submit_attempt(&w, &a, 13_000).unwrap();
        let a = j.attempt(&w.id, &pid).unwrap().unwrap();

        let hidden = attempt_report(&j, &w, &a, "Иванов", false).unwrap();
        assert!(hidden.questions.is_empty(), "без разбора — никаких деталей");
        assert_eq!(hidden.right, 0);

        let full = attempt_report(&j, &w, &a, "Иванов", true).unwrap();
        let q3 = full.questions.iter().find(|q| q.id == "q3").unwrap();
        assert_eq!(q3.given, Some(Answer::Text("0,25".into())));
        assert!(q3.answered && !q3.is_correct);
        assert_eq!(q3.key, Some(serde_json::json!(["0,5", "половина"])));

        let stats = question_stats(&j, &w).unwrap();
        let s3 = stats.iter().find(|s| s.id == "q3").unwrap();
        assert_eq!(s3.wrong_answers, vec![WrongAnswer { text: "0,25".into(), count: 1 }]);
    }

    #[test]
    fn matching_and_ordering_report() {
        use crate::works::tests::{map, matching_question, ordering_question, sample_doc};
        let mut doc = sample_doc();
        doc.questions = vec![matching_question(), ordering_question()];
        let j = Journal::in_memory().unwrap();
        let l = j.start_lesson(crate::lessons::LessonMode::Open, None, None, 1_000).unwrap();
        let p = j
            .join_lesson(
                &crate::lessons::JoinRequest { lesson_id: l.id.clone(), student_id: None, name: Some("Иванов Иван".into()), code: Some(l.join_code.clone()) },
                1_000,
            )
            .unwrap()
            .participant;
        let w = j.start_work(&l.id, &doc, None, &WorkSettings::default(), None, 10_000).unwrap();
        let a = j.open_attempt(&w, &p.id, 11_000).unwrap();
        j.save_answer(&w, &a, "m", &map(&[("p1", "p1"), ("p2", "x1")]), 12_000).unwrap();
        j.save_answer(&w, &a, "o", &pick(&["i2", "i1", "i3"]), 12_000).unwrap();
        j.submit_attempt(&w, &a, 13_000).unwrap();
        let a = j.attempt(&w.id, &p.id).unwrap().unwrap();

        let r = attempt_report(&j, &w, &a, "Иванов", true).unwrap();
        let m = r.questions.iter().find(|q| q.id == "m").unwrap();
        assert!(!m.is_correct);
        assert_eq!(m.key, Some(serde_json::json!({ "p1": "p1", "p2": "p2" })));
        assert_eq!(m.parts.as_ref().unwrap()["right"].as_array().unwrap().len(), 3);
        let hidden = attempt_report(&j, &w, &a, "Иванов", false).unwrap();
        assert!(hidden.questions.is_empty());

        let stats = question_stats(&j, &w).unwrap();
        assert_eq!(stats[0].wrong_answers, vec![WrongAnswer { text: "Италия → Лондон".into(), count: 1 }]);
        assert_eq!(stats[1].wrong_answers, vec![WrongAnswer { text: "2, 1, 3".into(), count: 1 }]);
    }

    #[test]
    fn cloze_report_and_stats() {
        use crate::works::tests::{cloze_question, map, sample_doc};
        let mut doc = sample_doc();
        doc.questions = vec![cloze_question()];
        let j = Journal::in_memory().unwrap();
        let l = j.start_lesson(crate::lessons::LessonMode::Open, None, None, 1_000).unwrap();
        let p = j
            .join_lesson(
                &crate::lessons::JoinRequest { lesson_id: l.id.clone(), student_id: None, name: Some("Иванов Иван".into()), code: Some(l.join_code.clone()) },
                1_000,
            )
            .unwrap()
            .participant;
        let w = j.start_work(&l.id, &doc, None, &WorkSettings::default(), None, 10_000).unwrap();
        let a = j.open_attempt(&w, &p.id, 11_000).unwrap();
        j.save_answer(&w, &a, "c", &map(&[("g1", "Лондон"), ("g2", "o2")]), 12_000).unwrap();
        j.submit_attempt(&w, &a, 13_000).unwrap();
        let a = j.attempt(&w.id, &p.id).unwrap().unwrap();
        let r = attempt_report(&j, &w, &a, "Иванов", true).unwrap();
        let c = &r.questions[0];
        assert!(!c.is_correct);
        assert_eq!(c.key, Some(serde_json::json!({ "g1": "Париж · Paris", "g2": "4" })));
        assert_eq!(c.parts.as_ref().unwrap()["results"], serde_json::json!({ "g1": false, "g2": false }));
        let stats = question_stats(&j, &w).unwrap();
        let texts: Vec<&str> = stats[0].wrong_answers.iter().map(|w| w.text.as_str()).collect();
        assert!(texts.contains(&"Пропуск 1: Лондон") && texts.contains(&"Пропуск 2: 5"), "{texts:?}");
    }

    #[test]
    fn essay_report_queue_and_stats() {
        use crate::works::tests::{essay_question, sample_doc};
        let mut doc = sample_doc();
        doc.questions = vec![essay_question()];
        let j = Journal::in_memory().unwrap();
        let l = j.start_lesson(crate::lessons::LessonMode::Open, None, None, 1_000).unwrap();
        let mk = |name: &str| {
            j.join_lesson(
                &crate::lessons::JoinRequest { lesson_id: l.id.clone(), student_id: None, name: Some(name.into()), code: Some(l.join_code.clone()) },
                1_000,
            )
            .unwrap()
            .participant
        };
        let (petrov, ivanov) = (mk("Петров Пётр"), mk("Иванов Иван"));
        let w = j.start_work(&l.id, &doc, None, &WorkSettings::default(), None, 10_000).unwrap();
        for (p, text) in [(&petrov, "Ответ Петрова"), (&ivanov, "Ответ Иванова")] {
            let a = j.open_attempt(&w, &p.id, 11_000).unwrap();
            j.save_answer(&w, &a, "e", &Answer::Text(text.into()), 12_000).unwrap();
            j.submit_attempt(&w, &a, 13_000).unwrap();
        }
        let queue = review_queue(&j, &w).unwrap();
        assert_eq!(queue.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), vec!["Иванов Иван", "Петров Пётр"]);
        assert_eq!(queue[0].answer, "Ответ Иванова");

        let a = j.attempt(&w.id, &ivanov.id).unwrap().unwrap();
        let before = attempt_report(&j, &w, &a, "Иванов", true).unwrap();
        assert!(before.pending_review && before.questions[0].pending);

        j.review_answer(&w, &a, "e", Some(3.0), Some("отлично"), 14_000).unwrap();
        let a = j.attempt(&w.id, &ivanov.id).unwrap().unwrap();
        let after = attempt_report(&j, &w, &a, "Иванов", true).unwrap();
        assert!(!after.pending_review);
        assert_eq!((after.score, after.questions[0].is_correct), (3.0, true));
        assert_eq!(after.questions[0].review.as_ref().unwrap().comment.as_deref(), Some("отлично"));

        let stats = question_stats(&j, &w).unwrap();
        assert_eq!((stats[0].reviewed, stats[0].correct, stats[0].avg_score), (1, 1, Some(3.0)));
    }

    #[test]
    fn matching_with_equal_right_parts_is_reported_by_content() {
        let j = Journal::in_memory().unwrap();
        let mut doc = crate::works::tests::sample_doc();
        doc.questions.truncate(1);
        let q = &mut doc.questions[0];
        (q.kind, q.options) = ("matching".into(), Vec::new());
        q.data = serde_json::json!({ "pairs": [
            { "id": "1", "left": "2", "right": "чётное" }, { "id": "2", "left": "4", "right": "чётное" }, { "id": "3", "left": "5", "right": "нечётное" }
        ] });
        let l = j.start_lesson(crate::lessons::LessonMode::Open, None, None, 1_000).unwrap();
        let w = j.start_work(&l.id, &doc, None, &WorkSettings::default(), None, 2_000).unwrap();
        // Второй ученик ошибся так же, но другим «чётным».
        for (name, given) in [("Иванов Иван", ["2", "3", "1"]), ("Петров Пётр", ["1", "3", "2"])] {
            let req = crate::lessons::JoinRequest { lesson_id: l.id.clone(), student_id: None, name: Some(name.into()), code: Some(l.join_code.clone()) };
            let p = j.join_lesson(&req, 1_000).unwrap().participant;
            let a = j.open_attempt(&w, &p.id, 3_000).unwrap();
            let answer = Answer::Map(["1", "2", "3"].iter().zip(given).map(|(l, r)| (l.to_string(), r.to_string())).collect());
            j.save_answer(&w, &a, "q1", &answer, 4_000).unwrap();
            j.submit_attempt(&w, &a, 5_000).unwrap();
            let a = j.attempt(&w.id, &p.id).unwrap().unwrap();
            let r = attempt_report(&j, &w, &a, name, true).unwrap();
            assert_eq!(r.questions[0].parts.as_ref().unwrap()["results"], serde_json::json!({ "1": true, "2": false, "3": false }));
            assert_eq!(r.questions[0].key.as_ref().unwrap()["1"], given[0], "верная часть — та, что названа");
        }
        let stats = question_stats(&j, &w).unwrap();
        assert_eq!(stats[0].wrong_answers.iter().map(|w| w.count).collect::<Vec<_>>(), [2, 2], "ошибки одни и те же");
    }
}
