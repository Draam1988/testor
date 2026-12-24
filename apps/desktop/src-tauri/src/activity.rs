//! Page visibility is a reported observation, independent of network presence.
use crate::{error::{AppError, AppResult}, journal::Journal, works::{Attempt, AttemptStatus, Work}};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ActivityEvent { pub id: String, pub at: u64, pub hidden: bool }

#[derive(Serialize, Debug, Clone, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ActivitySummary { pub count: u32, pub hidden_ms: u64, pub hidden: bool }

impl Journal {
    /// `Ok` — судьба каждого события решена, повторять пакет не нужно. Ошибка — не записано ничего.
    pub fn record_activity(&self, attempt: &Attempt, _work: &Work, events: &[ActivityEvent], now: u64) -> AppResult<()> {
        self.atomic(|| {
            if events.len() > 100 { return Err(AppError::new("Слишком много событий в запросе")); }
            let tx = self.conn();
            // Работу могли сдать или закрыть, пока запрос шёл: конец читается заново.
            let ended: Option<u64> = tx
                .query_row(
                    "SELECT COALESCE(a.submitted_at, w.ended_at) FROM attempts a JOIN works w ON w.id = a.work_id WHERE a.id = ?1",
                    [&attempt.id],
                    |r| r.get::<_, Option<i64>>(0),
                )?
                .map(|t| t as u64);
            let count: u32 = tx.query_row("SELECT COUNT(*) FROM activity_events WHERE attempt_id = ?1", [&attempt.id], |r| r.get(0))?;
            let mut added = 0;
            for event in events {
                // Решается по каждому событию: одно негодное не должно задерживать остальные.
                if event.id.is_empty() || event.id.len() > 100 { continue; }
                let existing: Option<(u64, bool)> = tx.query_row("SELECT COALESCE(reported_at, at), hidden FROM activity_events WHERE attempt_id = ?1 AND event_id = ?2", params![attempt.id, event.id], |r| Ok((r.get::<_, i64>(0)? as u64, r.get(1)?))).optional()?;
                if let Some((at, hidden)) = existing {
                    if at != event.at || hidden != event.hidden { return Err(AppError::new("Событие уже сохранено с другими данными")); }
                    continue;
                }
                if count + added >= 10_000 { continue; }
                // Часы телефона перевели во время работы: событие было, но верить его времени нельзя.
                let at = if event.at > now.saturating_add(5_000) {
                    now
                } else if event.at.saturating_add(5_000) < attempt.started_at {
                    attempt.started_at
                } else {
                    event.at
                };
                let reported = (at != event.at).then_some(i64::try_from(event.at).unwrap_or(i64::MAX));
                // A late retry is allowed, but a finished attempt cannot accrue new time.
                if ended.is_some_and(|end| at > end) { continue; }
                tx.execute("INSERT INTO activity_events (attempt_id, event_id, at, hidden, reported_at) VALUES (?1, ?2, ?3, ?4, ?5)", params![attempt.id, event.id, at as i64, event.hidden, reported])?;
                added += 1;
            }
            Ok(())
        })
    }

    pub fn activity_summary(&self, attempt: &Attempt, work: &Work, now: u64) -> AppResult<ActivitySummary> {
        let end = now.min(attempt.submitted_at.unwrap_or(now)).min(work.ended_at.unwrap_or(now));
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT at, hidden FROM activity_events WHERE attempt_id = ?1 ORDER BY at, COALESCE(reported_at, at), event_id")?;
        let events = stmt.query_map([&attempt.id], |r| Ok((r.get::<_, i64>(0)? as u64, r.get::<_, bool>(1)?)))?;
        let mut result = ActivitySummary::default();
        let mut since = None;
        for event in events {
            let (at, hidden) = event?;
            if at > end { continue; }
            let at = at.max(attempt.started_at);
            match (hidden, since) {
                (true, None) => { result.count += 1; since = Some(at); }
                (false, Some(start)) => { result.hidden_ms += at.saturating_sub(start); since = None; }
                _ => {}
            }
        }
        if let Some(start) = since { result.hidden_ms += end.saturating_sub(start); }
        result.hidden = since.is_some() && attempt.status == AttemptStatus::InProgress && work.ended_at.is_none();
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lessons::{JoinRequest, LessonMode};

    #[test]
    fn durable_events_stop_at_submission_and_invalid_batch_is_atomic() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("journal.db");
        let j = Journal::open(&path).unwrap();
        let lesson = j.start_lesson(LessonMode::Open, None, None, 1000).unwrap();
        let participant = j.join_lesson(&JoinRequest {
            lesson_id: lesson.id.clone(), student_id: None,
            name: Some("Тест Событий".into()), code: Some(lesson.join_code),
        }, 1000).unwrap().participant;
        let work = j.start_work(&lesson.id, &crate::works::tests::sample_doc(), None, &Default::default(), None, 2000).unwrap();
        let attempt = j.open_attempt(&work, &participant.id, 3000).unwrap();
        let hide = ActivityEvent { id: "hide".into(), at: 4000, hidden: true };
        j.record_activity(&attempt, &work, &[hide.clone()], 5000).unwrap();
        // A conflicting retry must roll back the whole batch, including earlier inserts.
        let show = ActivityEvent { id: "show".into(), at: 4500, hidden: false };
        let conflict = ActivityEvent { hidden: false, ..hide.clone() };
        assert!(j.record_activity(&attempt, &work, &[show.clone(), conflict], 5000).is_err());
        assert_eq!(j.activity_summary(&attempt, &work, 6000).unwrap(), ActivitySummary { count: 1, hidden_ms: 2000, hidden: true });
        j.submit_attempt(&work, &attempt, 7000).unwrap();
        drop(j);
        let j = Journal::open(&path).unwrap();
        let attempt = j.attempt(&work.id, &participant.id).unwrap().unwrap();
        let finished = ActivitySummary { count: 1, hidden_ms: 3000, hidden: false };
        assert_eq!(j.activity_summary(&attempt, &work, 8000).unwrap(), finished);
        assert_eq!(j.activity_summary(&attempt, &work, 80_000).unwrap(), finished);
        // A delayed earlier return corrects the duration even after submission/restart.
        j.record_activity(&attempt, &work, &[show], 80_000).unwrap();
        assert_eq!(j.activity_summary(&attempt, &work, 80_000).unwrap(), ActivitySummary { count: 1, hidden_ms: 500, hidden: false });
        let late = ActivityEvent { id: "after-submission".into(), at: 9000, hidden: true };
        j.record_activity(&attempt, &work, &[late], 80_000).unwrap();
        assert_eq!(j.activity_summary(&attempt, &work, 80_000).unwrap().count, 1);
        assert!(j.record_activity(&attempt, &work, &vec![hide; 101], 80_000).is_err());
    }

    #[test]
    fn wrong_clock_does_not_stop_the_count() {
        let j = Journal::in_memory().unwrap();
        let lesson = j.start_lesson(LessonMode::Open, None, None, 1000).unwrap();
        let req = JoinRequest { lesson_id: lesson.id.clone(), student_id: None, name: Some("Тест Событий".into()), code: Some(lesson.join_code) };
        let participant = j.join_lesson(&req, 1000).unwrap().participant;
        let work = j.start_work(&lesson.id, &crate::works::tests::sample_doc(), None, &Default::default(), None, 2000).unwrap();
        let attempt = j.open_attempt(&work, &participant.id, 30_000).unwrap();
        let event = |id: &str, at, hidden| ActivityEvent { id: id.into(), at, hidden };
        let summary = |now| j.activity_summary(&attempt, &work, now).unwrap();

        // Часы перевели на 10 минут вперёд; уход и возврат пришли сразу, каждый своим запросом.
        let (hide, show) = (event("1", 640_000, true), event("2", 643_000, false));
        j.record_activity(&attempt, &work, std::slice::from_ref(&hide), 40_000).unwrap();
        j.record_activity(&attempt, &work, &[hide.clone(), show.clone()], 43_000).unwrap();
        assert_eq!(summary(50_000), ActivitySummary { count: 1, hidden_ms: 3000, hidden: false });
        // Повтор не задваивает и не считается конфликтом; негодный id не мешает соседям.
        j.record_activity(&attempt, &work, &[hide, event("", 44_000, true), show, event("3", 45_000, true)], 46_000).unwrap();
        assert_eq!(summary(46_000), ActivitySummary { count: 2, hidden_ms: 4000, hidden: true });
        // Оба события пришли одним пакетом: порядок сохраняется, длительность неизвестна.
        j.record_activity(&attempt, &work, &[event("4", 46_000, false), event("6", 700_000, true), event("5", 700_500, false)], 47_000).unwrap();
        assert_eq!(summary(48_000), ActivitySummary { count: 3, hidden_ms: 4000, hidden: false });
        // Время раньше начала работы.
        j.record_activity(&attempt, &work, &[event("0", 5, true)], 48_000).unwrap();
        assert_eq!(summary(48_000).count, 3, "первый уход сдвинулся к началу работы");
    }

    #[test]
    fn limit_does_not_reject_the_batch() {
        let j = Journal::in_memory().unwrap();
        let lesson = j.start_lesson(LessonMode::Open, None, None, 1000).unwrap();
        let req = JoinRequest { lesson_id: lesson.id.clone(), student_id: None, name: Some("Тест Событий".into()), code: Some(lesson.join_code) };
        let participant = j.join_lesson(&req, 1000).unwrap().participant;
        let work = j.start_work(&lesson.id, &crate::works::tests::sample_doc(), None, &Default::default(), None, 2000).unwrap();
        let attempt = j.open_attempt(&work, &participant.id, 3000).unwrap();
        let event = |n: u64| ActivityEvent { id: format!("{n}"), at: 3000 + n, hidden: n.is_multiple_of(2) };
        for batch in 0..100 {
            let events: Vec<_> = (batch * 100..(batch + 1) * 100 - u64::from(batch == 99)).map(event).collect();
            j.record_activity(&attempt, &work, &events, 20_000).unwrap();
        }
        j.record_activity(&attempt, &work, &[event(9999), event(10_000), event(10_001)], 20_000).unwrap();
        let saved: u32 = j.conn().query_row("SELECT COUNT(*) FROM activity_events", [], |r| r.get(0)).unwrap();
        assert_eq!(saved, 10_000);
    }
}
