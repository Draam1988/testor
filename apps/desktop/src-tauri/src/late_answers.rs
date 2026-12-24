//! Ответы, пришедшие после конца работы: телефон был без связи, пока работа закрывалась.
//!
//! В балл не входят, засчитать их нельзя (решение владельца): учитель их только видит.
//! Засчитанные в прежней версии остаются в балле.

use crate::answer::Answer;
use crate::error::{AppError, AppResult};
use crate::journal::Journal;
use crate::lessons::Participant;
use crate::works::{check_answer, AttemptStatus};
use rusqlite::params;
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq)]
pub struct LateAnswer {
    pub question_id: String,
    /// Подпись телефона, который прислал ответ.
    pub sender_id: String,
    pub answer: Answer,
    pub received_at: u64,
    /// К этому моменту ученик уже открывал разбор с верными ответами.
    pub after_report: bool,
    /// К этому моменту разбор этой работы уже открывал кто-то из класса.
    pub after_class_report: bool,
    /// С телефона, с которого ученика сбросили: ответ мог быть дан раньше сохранённого.
    pub old_phone: bool,
    /// Решение учителя в прежней версии программы; у новых ответов — None.
    pub accepted: Option<bool>,
}

#[derive(Debug, PartialEq)]
pub enum LateOutcome {
    /// Попытка ещё открыта: ответы надо слать обычным путём, телефон их не удаляет.
    StillOpen,
    /// Сколько поздних ответов попытки не засчитано.
    Stored(u32),
}

impl Journal {
    #[cfg(test)]
    pub fn save_late_answers(
        &self,
        participant: &Participant,
        work_id: &str,
        answers: &HashMap<String, Answer>,
        now: u64,
    ) -> AppResult<LateOutcome> {
        self.store_late_answers(participant, work_id, answers, (&participant.id, false), now)
    }

    /// Принимает неотправленные ответы закрытой попытки. Повтор безопасен: первый присланный
    /// телефоном ответ на вопрос остаётся, поэтому подменить его позже нельзя.
    pub(crate) fn store_late_answers(
        &self,
        participant: &Participant,
        work_id: &str,
        answers: &HashMap<String, Answer>,
        (sender_id, old_phone): (&str, bool),
        now: u64,
    ) -> AppResult<LateOutcome> {
        self.atomic(|| {
            let work = self.work(work_id)?.ok_or_else(|| AppError::new("Работа не найдена"))?;
            let attempt = self.attempt(work_id, &participant.id)?.ok_or_else(|| AppError::new("Работа не открыта"))?;
            if attempt.status == AttemptStatus::InProgress {
                return Ok(LateOutcome::StillOpen);
            }
            let doc = self.work_doc(work_id)?;
            let saved = self.answers(&attempt.id)?;
            let report_seen: bool =
                self.conn().query_row("SELECT report_seen_at IS NOT NULL FROM attempts WHERE id = ?1", [&attempt.id], |r| r.get(0))?;
            // Засчитанный учителем поздний ответ — не «данный вовремя»: ответ другого телефона учитель тоже увидит.
            let accepted: Vec<String> =
                self.late_answers(&attempt.id)?.into_iter().filter(|l| l.accepted == Some(true)).map(|l| l.question_id).collect();
            for (qid, answer) in answers {
                let Some(q) = doc.questions.iter().find(|q| &q.id == qid && attempt.question_order.contains(qid)) else { continue };
                let answer = if q.kind == "matching" {
                    let aliases = crate::matching_public::aliases(self, &attempt, q)?;
                    match crate::matching_public::decode_answer(answer, &aliases) {
                        Ok(a) => a,
                        Err(_) => continue,
                    }
                } else {
                    answer.clone()
                };
                let on_time = saved.get(qid);
                if answer.is_empty()
                    || check_answer(q, &answer).is_err()
                    // Потерялось только подтверждение: ответ дошёл вовремя.
                    || on_time == Some(&answer)
                    || (work.settings.lock_answers && on_time.is_some() && !accepted.contains(qid))
                {
                    continue;
                }
                self.conn().execute(
                    "INSERT INTO late_answers (attempt_id, question_id, option_ids, received_at, after_report, old_phone, sender_id)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) ON CONFLICT DO NOTHING",
                    params![attempt.id, qid, serde_json::to_string(&answer)?, now as i64, report_seen, old_phone, sender_id],
                )?;
            }
            Ok(LateOutcome::Stored(self.late_not_counted(&attempt.id)?))
        })
    }

    pub fn late_answers(&self, attempt_id: &str) -> AppResult<Vec<LateAnswer>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT question_id, option_ids, received_at, after_report, accepted,
                    received_at >= (SELECT MIN(o.report_seen_at) FROM attempts o
                                    JOIN attempts mine ON mine.work_id = o.work_id WHERE mine.id = attempt_id),
                    old_phone, sender_id
             FROM late_answers WHERE attempt_id = ?1 ORDER BY received_at, sender_id",
        )?;
        let rows = stmt.query_map([attempt_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get(3)?, r.get(4)?, r.get::<_, Option<bool>>(5)?, r.get(6)?, r.get(7)?))
        })?;
        rows.map(|row| {
            let (question_id, json, received_at, after_report, accepted, after_class, old_phone, sender_id) = row?;
            Ok(LateAnswer {
                question_id,
                sender_id,
                answer: serde_json::from_str(&json)?,
                received_at: received_at as u64,
                after_report,
                after_class_report: after_class.unwrap_or(false),
                old_phone,
                accepted,
            })
        })
        .collect()
    }

    /// Вопросы, поздний ответ на которые не вошёл в балл. Вошедшие бывают только у прежней версии.
    pub fn late_not_counted(&self, attempt_id: &str) -> AppResult<u32> {
        Ok(self.conn().query_row(
            "SELECT COUNT(*) FROM (SELECT 1 FROM late_answers WHERE attempt_id = ?1
                                   GROUP BY question_id HAVING MAX(COALESCE(accepted, 0)) = 0)",
            [attempt_id],
            |r| r.get(0),
        )?)
    }

    /// Решение учителя, записанное прежней версией программы.
    #[cfg(test)]
    pub fn mark_late_by_old_version(&self, attempt_id: &str, question_id: &str, sender_id: &str, accepted: bool) {
        let sql = "UPDATE late_answers SET accepted = ?4 WHERE attempt_id = ?1 AND question_id = ?2 AND sender_id = ?3";
        assert_eq!(self.conn().execute(sql, params![attempt_id, question_id, sender_id, accepted]).unwrap(), 1);
    }

    /// Ученик получил разбор с верными ответами: поздний ответ после этого — уже не самостоятельный.
    pub fn mark_report_seen(&self, attempt_id: &str, now: u64) -> AppResult<()> {
        self.conn().execute(
            "UPDATE attempts SET report_seen_at = ?2 WHERE id = ?1 AND report_seen_at IS NULL",
            params![attempt_id, now as i64],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lessons::{JoinRequest, LessonMode};
    use crate::works::{tests::sample_doc, Attempt, Work, WorkSettings};

    struct Setup {
        j: Journal,
        p: Participant,
        w: Work,
        a: Attempt,
        right: (String, Answer),
    }

    fn setup(settings: WorkSettings) -> Setup {
        let j = Journal::in_memory().unwrap();
        let l = j.start_lesson(LessonMode::Open, None, None, 1000).unwrap();
        let req = JoinRequest { lesson_id: l.id.clone(), student_id: None, name: Some("Иванов".into()), code: Some(l.join_code.clone()) };
        let p = j.join_lesson(&req, 1000).unwrap().participant;
        let doc = sample_doc();
        let w = j.start_work(&l.id, &doc, None, &settings, None, 1000).unwrap();
        let a = j.open_attempt(&w, &p.id, 1100).unwrap();
        let q = doc.questions.iter().find(|q| q.kind == "single").unwrap();
        let right = (q.id.clone(), Answer::Choice(vec![q.options.iter().find(|o| o.correct).unwrap().id.clone()]));
        Setup { j, p, w, a, right }
    }

    fn late(s: &Setup, now: u64) -> LateOutcome {
        s.j.save_late_answers(&s.p, &s.w.id, &HashMap::from([s.right.clone()]), now).unwrap()
    }

    #[test]
    fn late_answer_never_counts() {
        let s = setup(WorkSettings::default());
        assert_eq!(late(&s, 1200), LateOutcome::StillOpen);
        assert!(s.j.late_answers(&s.a.id).unwrap().is_empty());
        s.j.end_lesson(&s.w.lesson_id, 1300).unwrap();
        assert_eq!(late(&s, 1400), LateOutcome::Stored(1));
        // Повтор ничего не меняет.
        assert_eq!(late(&s, 1500), LateOutcome::Stored(1));
        let score = || s.j.attempt(&s.w.id, &s.p.id).unwrap().unwrap().score.unwrap();
        assert_eq!(score(), 0.0);
        assert_eq!(s.j.late_answers(&s.a.id).unwrap()[0].received_at, 1400);

        assert_eq!(s.j.late_not_counted(&s.a.id).unwrap(), 1);
        assert!(s.j.answers(&s.a.id).unwrap().is_empty());
    }

    /// Засчитанный в прежней версии остаётся засчитанным, отклонённый — нет.
    #[test]
    fn decision_of_the_old_version_stays() {
        let s = setup(WorkSettings::default());
        s.j.end_work(&s.w.id, 1300).unwrap();
        late(&s, 1400);
        let not_counted = || s.j.late_not_counted(&s.a.id).unwrap();
        s.j.mark_late_by_old_version(&s.a.id, &s.right.0, &s.p.id, false);
        assert_eq!(not_counted(), 1);
        s.j.mark_late_by_old_version(&s.a.id, &s.right.0, &s.p.id, true);
        assert_eq!((not_counted(), late(&s, 1500)), (0, LateOutcome::Stored(0)));
        // Прежняя версия перенесла ответ в работу и записала балл: в карточке ученика он остаётся засчитанным.
        s.j.conn()
            .execute("INSERT INTO answers (attempt_id, question_id, option_ids, answered_at) SELECT attempt_id, question_id, option_ids, received_at FROM late_answers", [])
            .unwrap();
        let earned = sample_doc().questions.iter().find(|q| q.id == s.right.0).unwrap().points;
        let scored = serde_json::json!({ &s.right.0: { "p": earned } }).to_string();
        s.j.conn().execute("UPDATE attempts SET score = ?1, scored = ?2", params![earned, scored]).unwrap();
        let a = s.j.attempt(&s.w.id, &s.p.id).unwrap().unwrap();
        let shown = crate::reports::late_reports(&s.j, &s.w, &a).unwrap().remove(0);
        assert_eq!((a.score, shown.accepted, shown.question.earned), (Some(earned), Some(true), earned));
    }

    #[test]
    fn first_late_answer_stays_and_junk_is_dropped() {
        let s = setup(WorkSettings::default());
        s.j.end_work(&s.w.id, 1300).unwrap();
        late(&s, 1400);
        let junk = HashMap::from([
            (s.right.0.clone(), Answer::Choice(vec!["нет такого".into()])),
            ("чужой вопрос".to_string(), Answer::Text("x".into())),
        ]);
        s.j.save_late_answers(&s.p, &s.w.id, &junk, 1500).unwrap();
        let list = s.j.late_answers(&s.a.id).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].answer, s.right.1);
    }

    #[test]
    fn delivered_and_locked_answers_are_not_late() {
        let s = setup(WorkSettings { lock_answers: true, ..Default::default() });
        s.j.save_answer(&s.w, &s.a, &s.right.0, &s.right.1, 1200).unwrap();
        s.j.end_work(&s.w.id, 1300).unwrap();
        assert_eq!(late(&s, 1400), LateOutcome::Stored(0));
        let doc = sample_doc();
        let q = doc.questions.iter().find(|q| q.id == s.right.0).unwrap();
        let other = Answer::Choice(vec![q.options.iter().find(|o| !o.correct).unwrap().id.clone()]);
        let changed = HashMap::from([(s.right.0.clone(), other)]);
        assert_eq!(s.j.save_late_answers(&s.p, &s.w.id, &changed, 1500).unwrap(), LateOutcome::Stored(0));
    }

    #[test]
    fn answer_after_seen_report_is_marked_and_deletion_cleans_up() {
        let s = setup(WorkSettings::default());
        s.j.end_lesson(&s.w.lesson_id, 1300).unwrap();
        s.j.mark_report_seen(&s.a.id, 1350).unwrap();
        late(&s, 1400);
        assert!(s.j.late_answers(&s.a.id).unwrap()[0].after_report);
        s.j.delete_work(&s.w.id).unwrap();
        let left: i64 = s.j.conn().query_row("SELECT COUNT(*) FROM late_answers", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0);
    }

    #[test]
    fn report_seen_by_a_classmate_is_marked() {
        let s = setup(WorkSettings::default());
        let lesson = s.j.active_lesson().unwrap().unwrap();
        let req = JoinRequest { lesson_id: lesson.id, student_id: None, name: Some("Петров".into()), code: Some(lesson.join_code) };
        let friend = s.j.join_lesson(&req, 1100).unwrap().participant;
        let fa = s.j.open_attempt(&s.w, &friend.id, 1100).unwrap();
        s.j.end_work(&s.w.id, 1300).unwrap();
        s.j.mark_report_seen(&fa.id, 1350).unwrap();
        late(&s, 1400);
        let l = s.j.late_answers(&s.a.id).unwrap().remove(0);
        assert_eq!((l.after_report, l.after_class_report), (false, true));
    }

    #[test]
    fn journal_shows_answers_not_counted() {
        let s = setup(WorkSettings::default());
        s.j.end_lesson(&s.w.lesson_id, 1300).unwrap();
        late(&s, 1400);
        let not_counted = || {
            let cell = crate::history::class_journal(&s.j, None).unwrap().cells[0].late_answers;
            let summary = crate::history::overview(&s.j).unwrap()[0].works[0].late;
            (cell, summary)
        };
        assert_eq!(not_counted(), (1, 1));
        s.j.mark_late_by_old_version(&s.a.id, &s.right.0, &s.p.id, false);
        assert_eq!(not_counted(), (1, 1), "отклонённый прежней версией тоже не засчитан");
        s.j.mark_late_by_old_version(&s.a.id, &s.right.0, &s.p.id, true);
        assert_eq!(not_counted(), (0, 0));
    }

    #[test]
    fn late_matching_uses_phone_ids_and_bounds_size() {
        let j = Journal::in_memory().unwrap();
        let l = j.start_lesson(LessonMode::Open, None, None, 1000).unwrap();
        let req = JoinRequest { lesson_id: l.id.clone(), student_id: None, name: Some("Иванов".into()), code: Some(l.join_code.clone()) };
        let p = j.join_lesson(&req, 1000).unwrap().participant;
        let mut doc = sample_doc();
        let q = crate::works::tests::matching_question();
        doc.questions = vec![q.clone()];
        let w = j.start_work(&l.id, &doc, None, &Default::default(), None, 1000).unwrap();
        let a = j.open_attempt(&w, &p.id, 1100).unwrap();
        let phone = crate::matching_public::aliases(&j, &a, &q).unwrap();
        j.end_work(&w.id, 1300).unwrap();
        let send = |answer: Answer| j.save_late_answers(&p, &w.id, &HashMap::from([(q.id.clone(), answer)]), 1400).unwrap();
        let canonical = crate::works::tests::map(&[("p1", "p1"), ("p2", "p2")]);
        assert_eq!(send(canonical.clone()), LateOutcome::Stored(0), "настоящие id телефону неизвестны");
        let mut answer = canonical;
        crate::matching_public::encode_answer(&mut answer, &phone);
        let Answer::Map(mut junk) = answer.clone() else { unreachable!() };
        junk.insert("выдумано".into(), String::new());
        assert_eq!(send(Answer::Map(junk)), LateOutcome::Stored(0));
        assert_eq!(send(answer), LateOutcome::Stored(1));
        assert_eq!(j.attempt(&w.id, &p.id).unwrap().unwrap().score, Some(0.0));
    }
}
