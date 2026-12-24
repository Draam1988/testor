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
    #[cfg(test)]
    pub fn record_activity(&self, attempt: &Attempt, _work: &Work, events: &[ActivityEvent], now: u64) -> AppResult<()> {
        self.record_activity_until(attempt, events, None, now)
    }

    /// `Ok` — судьба каждого события решена, повторять пакет не нужно. Ошибка — не записано ничего.
    /// `until` — граница для погашенной подписи: события после сброса не принимаются.
    pub fn record_activity_until(&self, attempt: &Attempt, events: &[ActivityEvent], until: Option<u64>, now: u64) -> AppResult<()> {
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
            let end = [ended, until].into_iter().flatten().min();
            let count: u32 = tx.query_row("SELECT COUNT(*) FROM activity_events WHERE attempt_id = ?1", [&attempt.id], |r| r.get(0))?;
            // Сброшенному телефону — половина: он не должен исчерпать запас нынешнего.
            let limit = if until.is_some() { 5_000 } else { 10_000 };
            let mut added = 0;
            for event in events {
                // Решается по каждому событию: одно негодное не должно задерживать остальные.
                if event.id.is_empty() || event.id.len() > 100 { continue; }
                let existing: Option<(u64, bool)> = tx.query_row("SELECT COALESCE(reported_at, at), hidden FROM activity_events WHERE attempt_id = ?1 AND event_id = ?2", params![attempt.id, event.id], |r| Ok((r.get::<_, i64>(0)? as u64, r.get(1)?))).optional()?;
                if let Some((at, hidden)) = existing {
                    if at != event.at.min(i64::MAX as u64) || hidden != event.hidden { return Err(AppError::new("Событие уже сохранено с другими данными")); }
                    continue;
                }
                if count + added >= limit { continue; }
                let named = i64::try_from(event.at).unwrap_or(i64::MAX);
                let clock_is_wrong = event.at > now.saturating_add(5_000) || event.at.saturating_add(5_000) < attempt.started_at;
                let at = if clock_is_wrong {
                    // Событие было, но когда — неизвестно: берётся время получения. Если попытка уже
                    // закончена — её конец: иначе уход пропал бы молча.
                    now.min(end.unwrap_or(now))
                } else {
                    event.at.min(now).max(attempt.started_at)
                };
                // A late retry is allowed, but a finished attempt cannot accrue new time.
                if end.is_some_and(|end| at > end) { continue; }
                // Сдвинутое событие не должно обогнать те, что телефон назвал позже: иначе возврат
                // окажется раньше ухода.
                let moved: Option<i64> = tx.query_row(
                    "SELECT MAX(at) FROM activity_events WHERE attempt_id = ?1 AND reported_at < ?2",
                    params![attempt.id, named],
                    |r| r.get(0),
                )?;
                let at = at.max(moved.unwrap_or(0) as u64);
                let reported = (at as i64 != named).then_some(named);
                tx.execute("INSERT INTO activity_events (attempt_id, event_id, at, hidden, reported_at) VALUES (?1, ?2, ?3, ?4, ?5)", params![attempt.id, event.id, at as i64, event.hidden, reported])?;
                added += 1;
            }
            Ok(())
        })
    }

    pub fn activity_summary(&self, attempt: &Attempt, work: &Work, now: u64) -> AppResult<ActivitySummary> {
        let end = now.min(attempt.submitted_at.unwrap_or(now)).min(work.ended_at.unwrap_or(now));
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT at, hidden, reported_at FROM activity_events WHERE attempt_id = ?1 ORDER BY at, COALESCE(reported_at, at), event_id")?;
        let events = stmt.query_map([&attempt.id], |r| Ok((r.get::<_, i64>(0)? as u64, r.get::<_, bool>(1)?, r.get::<_, Option<i64>>(2)?)))?;
        let mut result = ActivitySummary::default();
        let mut since: Option<(u64, Option<i64>)> = None;
        // События со сбитыми часами из одного пакета стоят на одном времени получения. Их уходы
        // вместе не длиннее промежутка от предыдущего времени до этого.
        let (mut group, mut group_from) = (attempt.started_at, attempt.started_at);
        let (mut from, mut spent) = (attempt.started_at, 0);
        for event in events {
            let (at, hidden, reported) = event?;
            if at > end { continue; }
            let at = at.max(attempt.started_at);
            if at != group { (group_from, group) = (group, at); }
            match (hidden, since) {
                (true, None) => { result.count += 1; 
                    since = Some((at, reported));
                    if from != group_from { (from, spent) = (group_from, 0); }
                }
                (false, Some((start, left))) => {
                    result.hidden_ms += match (left, reported) {
                        // Часы сбиты у обоих событий: разность верна и тогда, но не длиннее, чем могло быть.
                        (Some(left), Some(back)) => {
                            let ms = (back.saturating_sub(left).max(0) as u64).min(at.saturating_sub(from).saturating_sub(spent));
                            spent += ms;
                            ms
                        }
                        _ => at.saturating_sub(start),
                    };
                    since = None;
                }
                _ => {}
            }
        }
        if let Some((start, ..)) = since { result.hidden_ms += end.saturating_sub(start); }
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
        // Оба события пришли одним пакетом: порядок и длительность сохраняются.
        j.record_activity(&attempt, &work, &[event("4", 46_000, false), event("6", 700_000, true), event("5", 700_500, false)], 47_000).unwrap();
        assert_eq!(summary(48_000), ActivitySummary { count: 3, hidden_ms: 4500, hidden: false });
        // Время раньше начала работы: уход не растягивается на всю работу.
        j.record_activity(&attempt, &work, &[event("0", 5, true)], 48_000).unwrap();
        assert_eq!(summary(49_000), ActivitySummary { count: 4, hidden_ms: 5500, hidden: true });
        // Повтор события с невозможным временем — не конфликт.
        let absurd = [event("max", u64::MAX, false)];
        j.record_activity(&attempt, &work, &absurd, 50_000).unwrap();
        j.record_activity(&attempt, &work, &absurd, 51_000).unwrap();
        // Уход без связи дошёл после сдачи: он виден, хотя часы врут.
        j.submit_attempt(&work, &attempt, 60_000).unwrap();
        j.record_activity(&attempt, &work, &[event("7", 900_000, true), event("8", 903_000, false)], 70_000).unwrap();
        let attempt = j.attempt(&work.id, &participant.id).unwrap().unwrap();
        let total = j.activity_summary(&attempt, &work, 80_000).unwrap();
        assert_eq!((total.count, total.hidden), (5, false));
    }

    /// Часы сбиты, связи не было: несколько уходов пришли одним пакетом.
    #[test]
    fn several_leaves_in_one_batch_keep_their_length() {
        let hour = 3_600_000;
        let batch = |shift: u64| vec![(150_000 + shift, true), (151_000 + shift, false), (160_000 + shift, true), (460_000 + shift, false)];
        let with = |first: (u64, bool), rest: Vec<(u64, bool)>| [vec![first], rest].concat();
        for (events, count, hidden_ms) in [
            (batch(0), 2, 301_000),
            (batch(hour), 2, 301_000),
            (with((101_000 + hour, false), batch(hour)), 2, 301_000),
            (with((5, false), batch(0)), 2, 301_000),
            // Дольше, чем прошло времени, уходы длиться не могли.
            (vec![(hour, true), (2 * hour, false), (3 * hour, true), (4 * hour, false)], 2, 400_000),
        ] {
            let j = Journal::in_memory().unwrap();
            let lesson = j.start_lesson(LessonMode::Open, None, None, 1000).unwrap();
            let req = JoinRequest { lesson_id: lesson.id.clone(), student_id: None, name: Some("Тест Событий".into()), code: Some(lesson.join_code) };
            let participant = j.join_lesson(&req, 1000).unwrap().participant;
            let work = j.start_work(&lesson.id, &crate::works::tests::sample_doc(), None, &Default::default(), None, 2000).unwrap();
            let attempt = j.open_attempt(&work, &participant.id, 100_000).unwrap();
            let list: Vec<_> = events.iter().enumerate().map(|(i, &(at, hidden))| ActivityEvent { id: i.to_string(), at, hidden }).collect();
            j.record_activity(&attempt, &work, &list, 500_000).unwrap();
            assert_eq!(j.activity_summary(&attempt, &work, 500_000).unwrap(), ActivitySummary { count, hidden_ms, hidden: false }, "{events:?}");
        }
    }

    /// Одно событие пакета попадает в допуск, другое — нет: возврат не должен стать раньше ухода.
    #[test]
    fn moved_events_keep_their_order() {
        for (hidden, shown, now) in [(110_000, 113_000, 106_000), (24_000, 26_000, 50_000), (24_000, 35_000, 41_000)] {
            let j = Journal::in_memory().unwrap();
            let lesson = j.start_lesson(LessonMode::Open, None, None, 1000).unwrap();
            let req = JoinRequest { lesson_id: lesson.id.clone(), student_id: None, name: Some("Тест Событий".into()), code: Some(lesson.join_code) };
            let participant = j.join_lesson(&req, 1000).unwrap().participant;
            let work = j.start_work(&lesson.id, &crate::works::tests::sample_doc(), None, &Default::default(), None, 2000).unwrap();
            let attempt = j.open_attempt(&work, &participant.id, 30_000).unwrap();
            let events = [ActivityEvent { id: "ушёл".into(), at: hidden, hidden: true }, ActivityEvent { id: "вернулся".into(), at: shown, hidden: false }];
            j.record_activity(&attempt, &work, &events[..1], now).unwrap();
            j.record_activity(&attempt, &work, &events, now + 1).unwrap();
            let s = j.activity_summary(&attempt, &work, 600_000).unwrap();
            assert_eq!((s.count, s.hidden), (1, false), "{hidden} {shown}");
            assert!(s.hidden_ms <= 11_000, "{s:?}");
        }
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
