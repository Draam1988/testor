//! Сброс подписи и возвращение ученика: что переходит к новой подписи, а что нет.
//!
//! «Продолжит» — тот же ученик: попытки, уходы, предупреждения и выданные работы переходят к
//! вошедшему под тем же именем, запоздавшие запросы старого телефона идут туда же.
//! «Начать заново» — под именем писал другой: попытка исключена, цепочка обрывается.

use crate::activity::{PageClock, PhoneEvent};
use crate::signals::PhoneSignal;
use crate::answer::Answer;
use crate::error::{AppError, AppResult};
use crate::journal::{sort_key, Journal};
use crate::late_answers::LateOutcome;
use crate::lessons::{participant_from_row, Participant, PARTICIPANT_COLUMNS};
use crate::works::Attempt;
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use std::collections::HashMap;

/// Чей токен прислал телефон.
struct Sender {
    /// Подпись, чьим токеном прислано; отличается от владельца, если работу продолжил другой телефон.
    id: String,
    /// Кому сейчас принадлежит работа: сам участник или продолживший за него.
    owner: Participant,
    /// Момент сброса; None — подпись действует.
    removed_at: Option<u64>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ResetBreak {
    pub at: u64,
    /// Когда вошёл продолживший; None — до конца работы никто не вошёл.
    pub back: Option<u64>,
}

impl Journal {
    /// Сброс, после которого имя начинает заново: `work_id` (работа в строке пульта, даже уже
    /// завершённая) и идущие работы в итоги не войдут.
    pub fn remove_and_discard(&self, id: &str, work_id: &str) -> AppResult<()> {
        self.atomic(|| {
            let changed = self.conn().execute("UPDATE participants SET started_over = 1 WHERE id = ?1 AND removed = 0", [id])?;
            if changed == 0 {
                return Err(AppError::new("Этот ученик уже сброшен — посмотрите список ещё раз"));
            }
            self.conn().execute(
                "UPDATE attempts SET discarded = 1 WHERE participant_id = ?1
                 AND (work_id = ?2 OR work_id IN (SELECT id FROM works WHERE ended_at IS NULL))",
                [id, work_id],
            )?;
            self.remove_participant(id)
        })
    }

    /// Вошёл ученик под именем, которое сбрасывали. Вызывать внутри `atomic` входа.
    pub(crate) fn continue_after_reset(&self, new: &Participant) -> AppResult<()> {
        let removed: Vec<(Participant, bool)> = {
            let conn = self.conn();
            let mut stmt = conn.prepare(&format!(
                "SELECT {PARTICIPANT_COLUMNS}, started_over FROM participants
                 WHERE lesson_id = ?1 AND removed = 1 AND continued_by IS NULL ORDER BY rowid DESC"
            ))?;
            let list = stmt
                .query_map([&new.lesson_id], |r| Ok((participant_from_row(r)?, r.get("started_over")?)))?
                .collect::<Result<_, _>>()?;
            list
        };
        for (old, started_over) in removed {
            let same = match &new.student_id {
                Some(id) => old.student_id.as_ref() == Some(id),
                None => old.student_id.is_none() && sort_key(&old.name) == sort_key(&new.name),
            };
            if !same {
                continue;
            }
            // В открытом режиме личная работа выдана подписи, а не ученику из списка.
            for w in self.lesson_works(&new.lesson_id)? {
                if let Some(mut list) = w.assignees.filter(|l| l.contains(&old.id)) {
                    list.retain(|k| *k != old.id && *k != new.id);
                    list.push(new.id.clone());
                    self.conn().execute("UPDATE works SET assignees = ?2 WHERE id = ?1", params![w.id, serde_json::to_string(&list)?])?;
                }
            }
            if started_over {
                continue;
            }
            // Попытка в каждой работе одна: если их несколько (журнал старой версии), продолжается последняя.
            self.conn().execute("UPDATE OR IGNORE attempts SET participant_id = ?2 WHERE participant_id = ?1", [&old.id, &new.id])?;
            self.conn().execute("UPDATE participants SET continued_by = ?2 WHERE id = ?1", [&old.id, &new.id])?;
            self.conn().execute(
                "UPDATE participants SET warnings = MAX(warnings, ?2), warnings_shown = MAX(warnings_shown, ?3),
                     warned_at = NULLIF(MAX(IFNULL(warned_at, 0), IFNULL((SELECT warned_at FROM participants WHERE id = ?4), 0)), 0) WHERE id = ?1",
                params![new.id, old.warnings, old.warnings_shown, old.id],
            )?;
        }
        Ok(())
    }

    /// Перерывы из-за сброса подписи во время попытки: всё это время программа ученика не видела.
    pub(crate) fn reset_breaks(&self, attempt: &Attempt, end: u64) -> AppResult<Vec<ResetBreak>> {
        let list = self
            .conn()
            .prepare(
                "WITH RECURSIVE chain(id) AS (SELECT ?1 UNION SELECT p.id FROM participants p JOIN chain c ON p.continued_by = c.id)
                 SELECT old.removed_at, new.joined_at FROM participants old LEFT JOIN participants new ON new.id = old.continued_by
                 WHERE old.id IN chain AND old.removed = 1 AND old.removed_at >= ?2 AND old.removed_at < ?3 ORDER BY old.removed_at",
            )?
            .query_map(params![attempt.participant_id, attempt.started_at as i64, end as i64], |r| {
                let back = r.get::<_, Option<i64>>(1)?.map(|t| t as u64).filter(|t| *t < end);
                Ok(ResetBreak { at: r.get::<_, i64>(0)? as u64, back })
            })?
            .collect::<Result<_, _>>()?;
        Ok(list)
    }

    /// Запоздавшие запросы принимаются и после урока, и под погашенной подписью, если работа продолжена.
    fn late_sender(&self, token: &str) -> AppResult<Option<Sender>> {
        let row = |id: &str| {
            self.conn().query_row("SELECT continued_by FROM participants WHERE id = ?1", [id], |r| r.get::<_, Option<String>>(0))
        };
        let first: Option<(String, bool, Option<i64>)> = self
            .conn()
            .query_row("SELECT id, removed, removed_at FROM participants WHERE token = ?1", [token], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .optional()?;
        let Some((sender, removed, removed_at)) = first else { return Ok(None) };
        let mut id = sender.clone();
        while let Some(next) = row(&id)? {
            id = next;
        }
        let removed_at = removed.then(|| removed_at.unwrap_or(0) as u64);
        Ok(self.participant(&id)?.map(|owner| Sender { id: sender, owner, removed_at }))
    }

    pub fn participant_for_late_answers(&self, token: &str) -> AppResult<Option<Participant>> {
        Ok(self.late_sender(token)?.map(|s| s.owner))
    }

    /// Неотправленные ответы телефона. None — подпись неизвестна.
    pub fn accept_late_answers(
        &self,
        token: &str,
        work_id: &str,
        answers: HashMap<String, Answer>,
        now: u64,
    ) -> AppResult<Option<LateOutcome>> {
        self.atomic(|| {
            let Some(sender) = self.late_sender(token)? else { return Ok(None) };
            let Some(attempt) = self.attempt(work_id, &sender.owner.id)? else {
                return Err(AppError::new("Работа не открыта"));
            };
            let discarded: bool =
                self.conn().query_row("SELECT discarded FROM attempts WHERE id = ?1", [&attempt.id], |r| r.get(0))?;
            if discarded {
                return Err(AppError::new("Работа начата заново"));
            }
            // Пока работа идёт, ответы ждут на старом телефоне: в открытую работу сервер их сам не
            // дописывает — ученик их там не увидит. После конца они в балл не входят.
            if sender.removed_at.is_some_and(|at| attempt.started_at > at) {
                return Err(AppError::new("Работу начали уже после сброса этого телефона"));
            }
            self.store_late_answers(&sender.owner, work_id, &answers, (&sender.id, sender.removed_at.is_some()), now).map(Some)
        })
    }

    /// События ухода: у погашенной подписи — только случившиеся до сброса. None — подпись неизвестна.
    pub fn accept_activity_from(&self, token: &str, work_id: &str, events: &[PhoneEvent], page: &PageClock, now: u64) -> AppResult<Option<()>> {
        self.atomic(|| {
            let Some(sender) = self.late_sender(token)? else { return Ok(None) };
            if self.work(work_id)?.is_none_or(|w| w.lesson_id != sender.owner.lesson_id) {
                return Ok(None);
            }
            let Some(attempt) = self.attempt(work_id, &sender.owner.id)? else { return Ok(None) };
            // Работа начата уже после сброса — этот телефон в ней не был, что бы он ни прислал.
            if sender.removed_at.is_some_and(|at| attempt.started_at > at) {
                return Ok(None);
            }
            self.record_activity_until(&attempt, events, page, sender.removed_at, now).map(Some)
        })
    }

    /// Косвенные признаки — по тем же правилам, что и уходы.
    pub fn accept_signals(&self, token: &str, work_id: &str, signals: &[PhoneSignal], page: &PageClock, now: u64) -> AppResult<()> {
        self.atomic(|| {
            let Some(sender) = self.late_sender(token)? else { return Ok(()) };
            let Some(attempt) = self.attempt(work_id, &sender.owner.id)? else { return Ok(()) };
            if sender.removed_at.is_some_and(|at| attempt.started_at > at) {
                return Ok(());
            }
            // Проверка в этой работе выключена — взяться такому признаку неоткуда.
            let probed = self.work(work_id)?.is_some_and(|w| w.settings.probe().is_some());
            let signals: Vec<_> = signals.iter().filter(|s| probed || s.kind != "internet").cloned().collect();
            self.record_signals(&attempt, &signals, page, sender.removed_at, now)
        })
    }

    #[cfg(test)]
    pub fn accept_activity(&self, token: &str, work_id: &str, events: &[crate::activity::ActivityEvent], now: u64) -> AppResult<Option<()>> {
        let events: Vec<PhoneEvent> = events.iter().cloned().map(Into::into).collect();
        self.accept_activity_from(token, work_id, &events, &PageClock::default(), now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity::ActivityEvent;
    use crate::lessons::{JoinRequest, Lesson, LessonMode};

    /// Урок с начатой работой: ученик ответил верно, ушёл со страницы и получил предупреждение.
    fn started(mode: LessonMode) -> (Journal, Lesson, JoinRequest, Participant, crate::works::Work) {
        let j = Journal::in_memory().unwrap();
        let class = j.create_class("5А", 1).unwrap();
        let student = j.add_students(&class.id, &["Иванов Иван".into()], 1).unwrap().added.remove(0);
        let named = mode == LessonMode::Named;
        let l = j.start_lesson(mode, named.then_some(class.id.as_str()), None, 1000).unwrap();
        let req = JoinRequest {
            lesson_id: l.id.clone(),
            student_id: named.then_some(student.id),
            name: (!named).then(|| "Иванов Иван".into()),
            code: Some(l.join_code.clone()),
        };
        let p = j.join_lesson(&req, 1000).unwrap().participant;
        let doc = crate::works::tests::sample_doc();
        let w = j.start_work(&l.id, &doc, None, &Default::default(), None, 1000).unwrap();
        let a = j.open_attempt(&w, &p.id, 1100).unwrap();
        let q = doc.questions.iter().find(|q| q.kind == "single").unwrap();
        let right = q.options.iter().find(|o| o.correct).unwrap().id.clone();
        j.save_answer(&w, &a, &q.id, &crate::answer::Answer::Choice(vec![right]), 1200).unwrap();
        let event = |id: &str, at, hidden| crate::activity::ActivityEvent { id: id.into(), at, hidden };
        j.record_activity(&a, &w, &[event("1", 1300, true), event("2", 1400, false)], 1500).unwrap();
        j.warn_participant(&p.id).unwrap();
        assert!(j.warning_shown(&p.id).unwrap() && !j.warning_shown(&p.id).unwrap());
        (j, l, req, p, w)
    }

    #[test]
    fn unseen_wake_up_survives_the_reset() {
        let (j, _, req, old, _) = started(LessonMode::Named);
        j.warn_participant(&old.id).unwrap();
        j.remove_participant(&old.id).unwrap();
        let new = j.join_lesson(&req, 1600).unwrap().participant;
        let new = j.participant(&new.id).unwrap().unwrap();
        assert_eq!(((new.warnings, new.warnings_shown), j.pending_warning(&new).unwrap()), ((2, Some(1)), Some(2)));
        // Вошёл, когда показы ещё не считали: прежние не всплывают, новое — показывается.
        j.conn().execute("UPDATE participants SET warnings_shown = NULL, warned_at = NULL", []).unwrap();
        assert_eq!(j.pending_warning(&j.participant(&new.id).unwrap().unwrap()).unwrap(), None);
        j.warn_participant(&new.id).unwrap();
        assert_eq!(j.pending_warning(&j.participant(&new.id).unwrap().unwrap()).unwrap(), Some(3));
        assert!(j.warnings_seen(&new.id, 3).unwrap());
    }

    #[test]
    fn returned_pupil_continues_the_same_work() {
        for mode in [LessonMode::Named, LessonMode::Open] {
            let (j, l, req, old, w) = started(mode);
            let before = j.attempt(&w.id, &old.id).unwrap().unwrap();
            // Два сброса подряд: продолжается всё та же попытка.
            j.remove_participant(&old.id).unwrap();
            let middle = j.join_lesson(&req, 1600).unwrap().participant;
            j.remove_participant(&middle.id).unwrap();
            let new = j.join_lesson(&req, 1700).unwrap().participant;
            assert_eq!((new.warnings, new.warnings_shown), (1, Some(1)));
            assert_eq!(j.pending_warning(&new).unwrap(), None);
            let a = j.open_attempt(&w, &new.id, 1800).unwrap();
            assert_eq!(a.id, before.id);
            assert_eq!(j.answers(&a.id).unwrap().len(), 1);
            assert_eq!(j.activity_summary(&a, &w, 2000).unwrap().count, 1);

            j.end_lesson(&l.id, 3000).unwrap();
            let r = crate::history::work_results(&j, &w.id).unwrap();
            assert_eq!(r.rows.len(), 1);
            assert!(r.rows[0].score.unwrap() > 0.0 && r.absent.is_empty());
        }
    }

    #[test]
    fn late_answers_of_the_old_phone_follow_the_pupil() {
        let (j, l, req, old, w) = started(LessonMode::Named);
        let token: String = j.conn().query_row("SELECT token FROM participants WHERE id = ?1", [&old.id], |r| r.get(0)).unwrap();
        j.remove_participant(&old.id).unwrap();
        let new = j.join_lesson(&req, 1600).unwrap().participant;
        j.end_lesson(&l.id, 3000).unwrap();
        let owner = j.participant_for_late_answers(&token).unwrap().unwrap();
        assert_eq!(owner.id, new.id);
        assert!(j.save_late_answers(&owner, &w.id, &Default::default(), 3100).is_ok());
    }

    #[test]
    fn time_between_reset_and_return_is_visible() {
        let (j, l, req, old, w) = started(LessonMode::Named);
        let reset_at = |id: &str, at: i64| {
            j.remove_participant(id).unwrap();
            j.conn().execute("UPDATE participants SET removed_at = ?2 WHERE id = ?1", params![id, at]).unwrap();
        };
        let breaks = |id: &str| {
            let a = j.attempt(&w.id, id).unwrap().unwrap();
            let resets = j.watch(&a, &j.work(&w.id).unwrap().unwrap(), 9000).unwrap().resets;
            resets.iter().map(|b| (b.at, b.back)).collect::<Vec<_>>()
        };
        reset_at(&old.id, 2000);
        assert_eq!(breaks(&old.id), [(2000, None)]);
        let middle = j.join_lesson(&req, 3000).unwrap().participant;
        reset_at(&middle.id, 4000);
        let new = j.join_lesson(&req, 5000).unwrap().participant;
        assert_eq!(breaks(&new.id), [(2000, Some(3000)), (4000, Some(5000))]);
        // Сброс до начала попытки к ней не относится.
        j.conn().execute("UPDATE participants SET removed_at = 1000 WHERE id = ?1", [&old.id]).unwrap();
        assert_eq!(breaks(&new.id), [(4000, Some(5000))]);
        j.conn().execute("UPDATE participants SET removed_at = 2000 WHERE id = ?1", [&old.id]).unwrap();
        // Сброс и вход после конца работы — тоже.
        reset_at(&new.id, 5500);
        let last = j.join_lesson(&req, 6500).unwrap().participant;
        j.end_lesson(&l.id, 6000).unwrap();
        reset_at(&last.id, 7000);
        assert_eq!(breaks(&last.id)[2..], [(5500, None)]);
    }

    #[test]
    fn started_over_attempt_is_out_of_totals() {
        let (j, l, req, old, w) = started(LessonMode::Named);
        let first = j.attempt(&w.id, &old.id).unwrap().unwrap();
        j.remove_and_discard(&old.id, &w.id).unwrap();
        assert!(j.work_progress(&w).unwrap().is_empty());
        let new = j.join_lesson(&req, 1600).unwrap().participant;
        assert_eq!(new.warnings, 0);
        assert_ne!(j.open_attempt(&w, &new.id, 1700).unwrap().id, first.id);
        j.end_lesson(&l.id, 3000).unwrap();
        let r = crate::history::work_results(&j, &w.id).unwrap();
        assert_eq!((r.rows.len(), r.rows[0].score), (1, Some(0.0)));
    }

    #[test]
    fn removed_pupil_who_never_returned_keeps_the_result() {
        let (j, l, _, old, w) = started(LessonMode::Named);
        j.remove_participant(&old.id).unwrap();
        j.end_lesson(&l.id, 3000).unwrap();
        let r = crate::history::work_results(&j, &w.id).unwrap();
        assert_eq!((r.rows.len(), r.absent.len()), (1, 0));
    }

    fn token(j: &Journal, p: &Participant) -> String {
        j.conn().query_row("SELECT token FROM participants WHERE id = ?1", [&p.id], |r| r.get(0)).unwrap()
    }

    fn event(id: &str, at: u64, hidden: bool) -> ActivityEvent {
        ActivityEvent { id: id.into(), at, hidden }
    }

    #[test]
    fn unsent_events_and_answers_of_the_old_phone_reach_the_continued_work() {
        let (j, _, req, old, w) = started(LessonMode::Named);
        let old_token = token(&j, &old);
        j.remove_participant(&old.id).unwrap();
        let reset: i64 = j.conn().query_row("SELECT removed_at FROM participants WHERE id = ?1", [&old.id], |r| r.get(0)).unwrap();
        let now = reset as u64 + 1000;
        let send = |id: &str, at| j.accept_activity(&old_token, &w.id, &[event(id, at, true), event(&format!("{id}b"), at + 10, false)], now).unwrap();
        // До возвращения событие ложится в прежнюю попытку, после — в продолженную; случившееся после сброса — никуда.
        assert!(send("3", 1500).is_some());
        let new = j.join_lesson(&req, 1600).unwrap().participant;
        assert!(send("4", 1550).is_some());
        assert!(send("5", reset as u64 + 500).is_some());
        let a = j.attempt(&w.id, &new.id).unwrap().unwrap();
        assert_eq!(j.activity_summary(&a, &w, now).unwrap().count, 3);

        // Ответы ждут конца работы, потом — решение учителя; сохранённый ответ сам не заменяется.
        let doc = crate::works::tests::sample_doc();
        let saved = j.answers(&a.id).unwrap();
        let answered = doc.questions.iter().find(|q| saved.contains_key(&q.id)).unwrap();
        let empty = doc.questions.iter().find(|q| !saved.contains_key(&q.id) && !q.options.is_empty()).unwrap();
        let wrong = |q: &crate::test_file::Question| Answer::Choice(vec![q.options.iter().find(|o| !o.correct).unwrap().id.clone()]);
        let late = HashMap::from([(answered.id.clone(), wrong(answered)), (empty.id.clone(), wrong(empty))]);
        let send = |late: &HashMap<String, Answer>| j.accept_late_answers(&old_token, &w.id, late.clone(), now).unwrap().unwrap();
        assert_eq!(send(&late), LateOutcome::StillOpen);
        j.end_work(&w.id, now).unwrap();
        assert_eq!(send(&late), LateOutcome::Stored(2));
        assert_eq!(j.answers(&a.id).unwrap(), saved);
        assert!(j.late_answers(&a.id).unwrap().iter().all(|l| l.old_phone));
        // Нынешний телефон прислал свой ответ на тот же вопрос: учитель видит оба.
        let newer = HashMap::from([(empty.id.clone(), Answer::Choice(empty.options.iter().filter(|o| o.correct).map(|o| o.id.clone()).collect()))]);
        j.save_late_answers(&new, &w.id, &newer, now + 1).unwrap();
        let of = |old: bool| j.late_answers(&a.id).unwrap().into_iter().find(|l| l.question_id == empty.id && l.old_phone == old).unwrap();
        assert_eq!((&of(true).answer, &of(false).answer), (&late[&empty.id], &newer[&empty.id]));
        assert_eq!(j.answers(&a.id).unwrap(), saved, "в балл не входит ни один");

        // В работу, начатую после сброса, старый телефон не пишет.
        let w2 = j.start_work(&w.lesson_id, &doc, None, &Default::default(), None, now).unwrap();
        j.open_attempt(&w2, &new.id, now).unwrap();
        j.end_work(&w2.id, now + 1).unwrap();
        assert!(j.accept_late_answers(&old_token, &w2.id, late, now + 2).is_err());
    }

    #[test]
    fn stranger_under_the_name_gets_nothing_into_the_real_pupils_work() {
        let (j, l, req, stranger, w1) = started(LessonMode::Named);
        let old_token = token(&j, &stranger);
        j.end_work(&w1.id, 1500).unwrap();
        let doc = crate::works::tests::sample_doc();
        let w2 = j.start_work(&l.id, &doc, None, &Default::default(), None, 1600).unwrap();
        j.open_attempt(&w2, &stranger.id, 1700).unwrap();
        j.remove_and_discard(&stranger.id, &w2.id).unwrap();
        let real = j.join_lesson(&req, 1800).unwrap().participant;
        assert_eq!(real.warnings, 0);
        let a = j.open_attempt(&w2, &real.id, 1900).unwrap();
        j.end_work(&w2.id, 2000).unwrap();
        let q = doc.questions.iter().find(|q| q.kind == "single").unwrap();
        let answers = HashMap::from([(q.id.clone(), Answer::Choice(vec![q.options[0].id.clone()]))]);
        assert!(j.accept_late_answers(&old_token, &w2.id, answers, 2100).is_err());
        assert!(j.late_answers(&a.id).unwrap().is_empty());
        // Работа 1 закончена до сброса и в строке пульта не была: её результат остаётся, но не достаётся новой подписи.
        assert!(j.attempt(&w1.id, &real.id).unwrap().is_none());
        assert_eq!(j.attempts(&w1.id).unwrap().len(), 1);
        assert!(j.remove_and_discard(&stranger.id, &w2.id).is_err(), "уже сброшен");
    }

    #[test]
    fn finished_work_can_be_started_over() {
        let (j, _, _, old, w) = started(LessonMode::Open);
        j.end_work(&w.id, 1500).unwrap();
        j.remove_and_discard(&old.id, &w.id).unwrap();
        assert!(crate::history::work_results(&j, &w.id).unwrap().rows.is_empty());
    }

    #[test]
    fn personal_work_follows_the_name_in_open_lesson() {
        for opened in [false, true] {
            let (j, l, req, old, common) = started(LessonMode::Open);
            j.end_work(&common.id, 1500).unwrap();
            let doc = crate::works::tests::sample_doc();
            let w = j.start_work(&l.id, &doc, None, &Default::default(), Some(std::slice::from_ref(&old.id)), 1600).unwrap();
            if opened {
                j.open_attempt(&w, &old.id, 1700).unwrap();
                j.remove_and_discard(&old.id, &w.id).unwrap();
            } else {
                j.remove_participant(&old.id).unwrap();
            }
            let new = j.join_lesson(&req, 1800).unwrap().participant;
            assert_eq!(j.work_for(&new).unwrap().unwrap().0.id, w.id);
            assert_eq!(j.work(&w.id).unwrap().unwrap().assignees.unwrap().len(), 1);
        }
    }

    #[test]
    fn request_of_the_old_phone_does_not_write_into_continued_attempt() {
        let (j, _, req, old, w) = started(LessonMode::Named);
        let stale = j.attempt(&w.id, &old.id).unwrap().unwrap();
        j.remove_participant(&old.id).unwrap();
        j.join_lesson(&req, 1600).unwrap();
        assert!(j.submit_attempt(&w, &stale, 1700).is_err());
    }

    /// Второй сброс подряд; ответ каждого телефона хранится отдельно, и ни один не входит в балл.
    #[test]
    fn every_phone_keeps_its_late_answer() {
        let (j, _, req, first, w) = started(LessonMode::Open);
        j.conn().execute("UPDATE works SET settings = json_set(settings, '$.lockAnswers', json('true'))", []).unwrap();
        let tokens: Vec<String> = [first]
            .into_iter()
            .chain((0..2).map(|_| {
                let current = j.participants(&w.lesson_id).unwrap().remove(0);
                j.remove_participant(&current.id).unwrap();
                j.join_lesson(&req, crate::now_ms()).unwrap().participant
            }))
            .map(|p| token(&j, &p))
            .collect();
        let owner = j.participant_by_token(&tokens[2]).unwrap().unwrap();
        let a = j.attempt(&w.id, &owner.id).unwrap().unwrap();
        let now = crate::now_ms();
        j.end_work(&w.id, now).unwrap();
        let saved = j.answers(&a.id).unwrap();
        let doc = crate::works::tests::sample_doc();
        let q = doc.questions.iter().find(|q| !saved.contains_key(&q.id) && q.options.len() > 2).unwrap();
        let answer = |i: usize| HashMap::from([(q.id.clone(), Answer::Choice(vec![q.options[i].id.clone()]))]);
        let send = |i: usize| j.accept_late_answers(&tokens[i], &w.id, answer(i), now + 1 + i as u64).unwrap().unwrap();
        assert_eq!(send(0), LateOutcome::Stored(1));
        assert_eq!(send(1), LateOutcome::Stored(1), "вопрос один");
        let late = j.late_answers(&a.id).unwrap();
        assert_eq!(late.iter().map(|l| l.old_phone).collect::<Vec<_>>(), [true, true]);
        send(2);
        let late = j.late_answers(&a.id).unwrap();
        assert_eq!((late.len(), late.iter().filter(|l| !l.old_phone).count()), (3, 1));
        assert_eq!(j.late_not_counted(&a.id).unwrap(), 1, "вопрос один");
        assert_eq!(j.answers(&a.id).unwrap(), saved);
    }

    /// Прежний владелец имени не может приписать уходы тому, кто вошёл под этим именем после него.
    #[test]
    fn old_phone_cannot_fill_the_next_pupils_count() {
        let j = Journal::in_memory().unwrap();
        let l = j.start_lesson(LessonMode::Open, None, None, 1000).unwrap();
        let req = JoinRequest { lesson_id: l.id.clone(), student_id: None, name: Some("Иванов Иван".into()), code: Some(l.join_code.clone()) };
        let stranger = j.join_lesson(&req, 1000).unwrap().participant;
        let old_token = token(&j, &stranger);
        j.remove_participant(&stranger.id).unwrap();
        let now = crate::now_ms();
        let pupil = j.join_lesson(&req, now).unwrap().participant;
        let w = j.start_work(&l.id, &crate::works::tests::sample_doc(), None, &Default::default(), None, now).unwrap();
        let a = j.open_attempt(&w, &pupil.id, now + 10_000).unwrap();
        for at in [0, now + 900_000, now + 11_000] {
            let events = [ActivityEvent { id: format!("{at}"), at, hidden: true }];
            assert!(j.accept_activity(&old_token, &w.id, &events, now + 12_000).unwrap().is_none());
        }
        assert_eq!(j.activity_summary(&a, &w, now + 12_000).unwrap().count, 0);
    }

    /// Часы телефона спешат, уход до сброса дошёл после него: он не теряется.
    #[test]
    fn fast_clock_does_not_hide_a_leave_before_the_reset() {
        let (j, _, req, first, w) = started(LessonMode::Open);
        let old_token = token(&j, &first);
        j.remove_participant(&first.id).unwrap();
        let new = j.join_lesson(&req, crate::now_ms()).unwrap().participant;
        let a = j.attempt(&w.id, &new.id).unwrap().unwrap();
        let now = crate::now_ms() + 1000;
        let before = j.activity_summary(&a, &w, now).unwrap().count;
        let events = [ActivityEvent { id: "f1".into(), at: now + 600_000, hidden: true }, ActivityEvent { id: "f2".into(), at: now + 603_000, hidden: false }];
        j.accept_activity(&old_token, &w.id, &events, now).unwrap().unwrap();
        assert_eq!(j.activity_summary(&a, &w, now).unwrap().count, before + 1);
    }
}
