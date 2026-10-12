//! Разбор результатов: попытка ученика по вопросам и сводка по работе.

use crate::error::AppResult;
use crate::journal::Journal;
use crate::works::{grade_question, percent, Attempt, AttemptStatus, ResultsPolicy, Work};
use serde::Serialize;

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
    pub is_correct: bool,
    pub options: Vec<OptionReport>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AttemptReport {
    pub work_id: String,
    pub title: String,
    pub name: String,
    pub status: AttemptStatus,
    pub score: f64,
    pub max_score: f64,
    pub percent: f64,
    pub grade: u8,
    pub questions: Vec<QuestionReport>,
}

/// Подробный разбор попытки. `reveal_correct` — показывать ли правильные варианты.
pub fn attempt_report(
    journal: &Journal,
    work: &Work,
    attempt: &Attempt,
    name: &str,
    reveal_correct: bool,
) -> AppResult<AttemptReport> {
    let doc = journal.work_doc(&work.id)?;
    let answers = journal.answers(&attempt.id)?;
    let questions: Vec<QuestionReport> = attempt
        .question_order
        .iter()
        .filter_map(|qid| doc.questions.iter().find(|q| &q.id == qid))
        .enumerate()
        .map(|(i, q)| {
            let chosen = answers.get(&q.id).cloned().unwrap_or_default();
            let earned = grade_question(q, &chosen);
            let order = attempt.option_order.get(&q.id);
            let options = match order {
                Some(ids) => ids.iter().filter_map(|id| q.options.iter().find(|o| &o.id == id)).collect(),
                None => q.options.iter().collect::<Vec<_>>(),
            };
            QuestionReport {
                number: i as u32 + 1,
                id: q.id.clone(),
                kind: q.kind.clone(),
                text: q.text.clone(),
                image_id: q.image_id.clone(),
                points: q.points,
                earned,
                answered: !chosen.is_empty(),
                is_correct: earned > 0.0,
                options: options
                    .into_iter()
                    .map(|o| OptionReport {
                        id: o.id.clone(),
                        text: o.text.clone(),
                        image_id: o.image_id.clone(),
                        chosen: chosen.contains(&o.id),
                        correct: reveal_correct.then_some(o.correct),
                    })
                    .collect(),
            }
        })
        .collect();
    let score: f64 = questions.iter().map(|q| q.earned).sum();
    let pct = percent(score, work.max_score);
    Ok(AttemptReport {
        work_id: work.id.clone(),
        title: work.title.clone(),
        name: name.to_string(),
        status: attempt.status,
        score,
        max_score: work.max_score,
        percent: pct,
        grade: work.settings.grade_scale.grade(pct),
        questions,
    })
}

/// Может ли ученик уже видеть свой результат.
pub fn results_available(work: &Work, attempt: &Attempt) -> bool {
    attempt.status != AttemptStatus::InProgress
        && match work.settings.results {
            ResultsPolicy::Immediate => true,
            ResultsPolicy::Manual => work.results_released_at.is_some(),
            ResultsPolicy::Never => false,
        }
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
pub struct QuestionStat {
    /// Номер в исходном тесте.
    pub number: u32,
    pub id: String,
    pub text: String,
    pub points: f64,
    /// Сколько учеников открыли работу.
    pub attempts: u32,
    pub answered: u32,
    pub correct: u32,
    pub options: Vec<OptionStat>,
}

/// Сводка по вопросам: сколько ответили верно, какие варианты выбирали.
pub fn question_stats(journal: &Journal, work: &Work) -> AppResult<Vec<QuestionStat>> {
    let doc = journal.work_doc(&work.id)?;
    let attempts = journal.attempts(&work.id)?;
    let all_answers = attempts
        .iter()
        .map(|a| journal.answers(&a.id))
        .collect::<AppResult<Vec<_>>>()?;

    Ok(doc
        .questions
        .iter()
        .enumerate()
        .map(|(i, q)| {
            let chosen_lists: Vec<&Vec<String>> = all_answers.iter().filter_map(|a| a.get(&q.id)).collect();
            QuestionStat {
                number: i as u32 + 1,
                id: q.id.clone(),
                text: q.text.clone(),
                points: q.points,
                attempts: attempts.len() as u32,
                answered: chosen_lists.len() as u32,
                correct: chosen_lists.iter().filter(|c| grade_question(q, c) > 0.0).count() as u32,
                options: q
                    .options
                    .iter()
                    .map(|o| OptionStat {
                        id: o.id.clone(),
                        text: o.text.clone(),
                        correct: o.correct,
                        chosen: chosen_lists.iter().filter(|c| c.contains(&o.id)).count() as u32,
                    })
                    .collect(),
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::works::tests::setup;
    use crate::works::WorkSettings;

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn report_marks_answers_and_hides_correct_when_asked() {
        let (j, w, pid) = setup(WorkSettings::default());
        let a = j.open_attempt(&w, &pid, 11_000).unwrap();
        j.save_answer(&w, &a, "q1", &ids(&["a"]), 12_000).unwrap();
        j.save_answer(&w, &a, "q2", &ids(&["d"]), 12_000).unwrap();
        j.submit_attempt(&w, &a, 13_000).unwrap();
        let a = j.attempt(&w.id, &pid).unwrap().unwrap();

        let r = attempt_report(&j, &w, &a, "Иванов Иван", false).unwrap();
        assert_eq!((r.score, r.max_score, r.grade), (1.0, 3.0, 2));
        assert!(r.questions[0].is_correct);
        assert!(!r.questions[1].is_correct);
        assert!(r.questions[1].answered);
        assert!(r.questions.iter().flat_map(|q| &q.options).all(|o| o.correct.is_none()));
        assert!(r.questions[0].options.iter().find(|o| o.id == "a").unwrap().chosen);

        let full = attempt_report(&j, &w, &a, "Иванов Иван", true).unwrap();
        let q2 = &full.questions[1];
        assert_eq!(q2.options.iter().filter(|o| o.correct == Some(true)).count(), 2);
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
            assert_eq!(results_available(&w, &a), expected, "{policy:?} released={released}");
        }
    }

    #[test]
    fn stats_count_correct_and_choices() {
        let (j, w, pid) = setup(WorkSettings::default());
        let a = j.open_attempt(&w, &pid, 11_000).unwrap();
        j.save_answer(&w, &a, "q1", &ids(&["b"]), 12_000).unwrap();
        let stats = question_stats(&j, &w).unwrap();
        assert_eq!((stats[0].attempts, stats[0].answered, stats[0].correct), (1, 1, 0));
        assert_eq!(stats[0].options.iter().find(|o| o.id == "b").unwrap().chosen, 1);
        assert_eq!(stats[1].answered, 0);
    }
}
