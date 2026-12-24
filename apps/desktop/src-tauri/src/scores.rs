//! Баллы попытки — один источник для всех экранов.
//!
//! Автопроверка выполняется один раз, при закрытии попытки, и записывается по вопросам в
//! `attempts.scored`. Разбор, лента, матрица, сводка и Excel читают записанное: новые правила
//! проверки не меняют уже выставленные оценки. Балл учителя за развёрнутый ответ — в `answers`.

use crate::answer::Answer;
use crate::error::{AppError, AppResult};
use crate::journal::Journal;
use crate::test_file::{Question, TestDoc};
use crate::works::{gap_is_right, grade_question, matching_results, AttemptStatus, ClozeData, MatchingData};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// Итог автопроверки одного ответа.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct Checked {
    #[serde(rename = "p")]
    pub earned: f64,
    /// Верны ли части ответа по отдельности: пропуск или пара → верна.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parts: BTreeMap<String, bool>,
}

/// Вопрос → итог. Вопросов без ответа здесь нет.
pub type Scores = HashMap<String, Checked>;

#[derive(Debug, Clone, PartialEq)]
pub struct AttemptScores {
    pub checked: Scores,
    /// Балл попытки вместе с оценками учителя.
    pub total: f64,
}

pub fn check(q: &Question, answer: &Answer) -> Checked {
    let mut parts = BTreeMap::new();
    if q.kind == "matching" {
        parts = matching_results(&MatchingData::of(q), answer);
    } else if let ("cloze", Answer::Map(m)) = (q.kind.as_str(), answer) {
        for g in ClozeData::of(q).ordered() {
            parts.insert(g.id.clone(), m.get(&g.id).is_some_and(|v| gap_is_right(g, v)));
        }
    }
    Checked { earned: grade_question(q, answer), parts }
}

pub fn check_all(doc: &TestDoc, answers: &HashMap<String, Answer>) -> Scores {
    doc.questions.iter().filter_map(|q| Some((q.id.clone(), check(q, answers.get(&q.id)?)))).collect()
}

/// То же по правилам, действовавшим, когда баллы по вопросам ещё не записывались.
fn check_all_v1(doc: &TestDoc, answers: &HashMap<String, Answer>) -> Scores {
    doc.questions.iter().filter_map(|q| Some((q.id.clone(), crate::grading_v1::check(q, answers.get(&q.id)?)))).collect()
}

impl Journal {
    /// Баллы попытки: у закрытой — записанные, у идущей — по ответам на сейчас.
    pub fn attempt_scores(&self, doc: &TestDoc, attempt_id: &str) -> AppResult<AttemptScores> {
        // Соединение не отпускаем: балл и ответы должны быть из одного состояния журнала.
        let _held = self.conn();
        let (status, score, stored): (String, Option<f64>, Option<String>) = self
            .conn()
            .query_row("SELECT status, score, scored FROM attempts WHERE id = ?1", [attempt_id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .optional()?
            .ok_or_else(|| AppError::new("Работа не открыта"))?;
        let open = AttemptStatus::parse(&status) == AttemptStatus::InProgress;
        let checked = match stored {
            Some(json) => serde_json::from_str(&json)?,
            None if open => check_all(doc, &self.answers(attempt_id)?),
            None => check_all_v1(doc, &self.answers(attempt_id)?),
        };
        let total = match score {
            Some(s) if !open => s,
            _ => self.total(doc, attempt_id, &checked)?,
        };
        Ok(AttemptScores { checked, total })
    }

    fn total(&self, doc: &TestDoc, attempt_id: &str, checked: &Scores) -> AppResult<f64> {
        let reviews = self.reviews(attempt_id)?;
        Ok(doc
            .questions
            .iter()
            .map(|q| match q.kind.as_str() {
                "essay" => reviews.get(&q.id).map_or(0.0, |r| r.score.min(q.points)),
                _ => checked.get(&q.id).map_or(0.0, |c| c.earned),
            })
            .sum())
    }

    /// Записывает баллы закрытой попытки. `recheck` — вопрос, ответ на который только что
    /// заменён; остальные остаются такими, какими их поставили при закрытии.
    /// Вызывать внутри `atomic` вместе с изменением, из-за которого балл поменялся.
    pub(crate) fn store_scores(&self, doc: &TestDoc, attempt_id: &str, recheck: Option<&str>) -> AppResult<f64> {
        let mut checked = self.attempt_scores(doc, attempt_id)?.checked;
        if let Some(q) = recheck.and_then(|id| doc.questions.iter().find(|q| q.id == id)) {
            match self.answers(attempt_id)?.get(&q.id) {
                Some(a) => checked.insert(q.id.clone(), check(q, a)),
                None => checked.remove(&q.id),
            };
        }
        let total = self.total(doc, attempt_id, &checked)?;
        self.conn().execute(
            "UPDATE attempts SET score = ?2, scored = ?3 WHERE id = ?1",
            params![attempt_id, total, serde_json::to_string(&checked)?],
        )?;
        Ok(total)
    }

    /// Баллы всех попыток работы: попытка → вопрос → итог.
    pub(crate) fn work_scores(&self, doc: &TestDoc, work_id: &str) -> AppResult<HashMap<String, Scores>> {
        let ids: Vec<String> = {
            let conn = self.conn();
            let mut stmt = conn.prepare("SELECT id FROM attempts WHERE work_id = ?1 AND discarded = 0")?;
            let ids = stmt.query_map([work_id], |r| r.get(0))?.collect::<Result<_, _>>()?;
            ids
        };
        ids.into_iter().map(|id| Ok((id.clone(), self.attempt_scores(doc, &id)?.checked))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lessons::{JoinRequest, LessonMode};
    use crate::works::{Attempt, Work};

    /// Закрытая попытка с верным ответом на первый вопрос.
    fn closed() -> (Journal, Work, Attempt, String) {
        let j = Journal::in_memory().unwrap();
        let l = j.start_lesson(LessonMode::Open, None, None, 1000).unwrap();
        let req = JoinRequest { lesson_id: l.id.clone(), student_id: None, name: Some("Иванов".into()), code: Some(l.join_code.clone()) };
        let p = j.join_lesson(&req, 1000).unwrap().participant;
        let doc = crate::works::tests::sample_doc();
        let w = j.start_work(&l.id, &doc, None, &Default::default(), None, 1000).unwrap();
        let a = j.open_attempt(&w, &p.id, 1100).unwrap();
        let q = doc.questions.iter().find(|q| q.kind == "single").unwrap();
        let right = q.options.iter().filter(|o| o.correct).map(|o| o.id.clone()).collect();
        j.save_answer(&w, &a, &q.id, &Answer::Choice(right), 1200).unwrap();
        j.submit_attempt(&w, &a, 1300).unwrap();
        (j, w, a, q.id.clone())
    }

    /// Числа одной попытки со всех экранов: лента, разбор, результаты работы (из них же матрица и Excel), сводка по вопросам.
    fn everywhere(j: &Journal, w: &Work, a: &Attempt, qid: &str) -> (f64, f64, f64, f64, u32, u32) {
        let feed = j.work_progress(w).unwrap().remove(0);
        let a = j.attempt(&w.id, &a.participant_id).unwrap().unwrap();
        let report = crate::reports::attempt_report(j, w, &a, "Иванов", true).unwrap();
        let row = crate::history::work_results(j, &w.id).unwrap().rows.remove(0);
        let stat = crate::reports::question_stats(j, w).unwrap().into_iter().find(|s| s.id == qid).unwrap();
        (feed.score.unwrap(), report.score, row.score.unwrap(), row.per_question.iter().sum(), feed.correct, stat.correct)
    }

    #[test]
    fn every_screen_reads_the_stored_score() {
        let (j, w, a, qid) = closed();
        let points = j.attempt(&w.id, &a.participant_id).unwrap().unwrap().score.unwrap();
        assert!(points > 0.0);
        assert_eq!(everywhere(&j, &w, &a, &qid), (points, points, points, points, 1, 1));
        // Правила проверки «изменились»: записанный итог расходится с тем, что дала бы проверка сейчас.
        j.conn()
            .execute(
                "UPDATE attempts SET score = 0, scored = ?2 WHERE id = ?1",
                [&a.id, &format!(r#"{{"{qid}":{{"p":0.0}}}}"#)],
            )
            .unwrap();
        assert_eq!(everywhere(&j, &w, &a, &qid), (0.0, 0.0, 0.0, 0.0, 0, 0));
    }

    #[test]
    fn late_answer_rechecks_only_its_own_question() {
        let (j, w, a, qid) = closed();
        j.conn().execute("UPDATE attempts SET score = 0, scored = '{}' WHERE id = ?1", [&a.id]).unwrap();
        let doc = j.work_doc(&w.id).unwrap();
        let other = doc.questions.iter().find(|q| q.id != qid && !q.options.is_empty()).unwrap();
        let right: Vec<String> = other.options.iter().filter(|o| o.correct).map(|o| o.id.clone()).collect();
        let p = j.participant(&a.participant_id).unwrap().unwrap();
        j.end_work(&w.id, 1400).unwrap();
        j.save_late_answers(&p, &w.id, &HashMap::from([(other.id.clone(), Answer::Choice(right))]), 1500).unwrap();
        j.decide_late_answer(&w.id, &p.id, &other.id, true).unwrap();
        let s = j.attempt_scores(&doc, &a.id).unwrap();
        assert_eq!(s.total, other.points, "прежний вопрос остался как был при закрытии");
        assert!(!s.checked.contains_key(&qid));
    }

    #[test]
    fn attempt_closed_by_old_version_keeps_its_total() {
        let (j, w, a, _) = closed();
        j.conn().execute("UPDATE attempts SET score = 7.5, scored = NULL WHERE id = ?1", [&a.id]).unwrap();
        let a = j.attempt(&w.id, &a.participant_id).unwrap().unwrap();
        assert_eq!(crate::reports::attempt_report(&j, &w, &a, "Иванов", true).unwrap().score, 7.5);
        assert_eq!(j.work_progress(&w).unwrap()[0].score, Some(7.5));
    }

    #[test]
    fn old_attempt_is_checked_by_old_rules() {
        let (j, w, a, _) = closed();
        let mut doc = (*j.work_doc(&w.id).unwrap()).clone();
        doc.questions[0].kind = "short".into();
        doc.questions[0].data = serde_json::json!({ "answers": ["don't"] });
        let qid = doc.questions[0].id.clone();
        let answers = HashMap::from([(qid.clone(), Answer::Text("don’t".into()))]);
        assert_eq!(check_all_v1(&doc, &answers)[&qid].earned, 0.0);
        assert_eq!(check_all(&doc, &answers)[&qid].earned, doc.questions[0].points);
        j.conn().execute("DELETE FROM answers", []).unwrap();
        j.conn()
            .execute("INSERT INTO answers (attempt_id, question_id, option_ids, answered_at) VALUES (?1, ?2, '\"don’t\"', 1)", [&a.id, &qid])
            .unwrap();
        j.conn().execute("UPDATE attempts SET score = 0, scored = NULL WHERE id = ?1", [&a.id]).unwrap();
        assert_eq!(j.attempt_scores(&doc, &a.id).unwrap().checked[&qid].earned, 0.0);
    }
}
