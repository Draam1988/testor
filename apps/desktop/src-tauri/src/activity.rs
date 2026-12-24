//! Page visibility is a reported observation, independent of network presence.
use crate::{error::{AppError, AppResult}, journal::Journal, works::{Attempt, AttemptStatus, Work}};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ActivityEvent { pub id: String, pub at: u64, pub hidden: bool }

/// Часы телефона и счётчик разошлись больше — времени телефона верить нельзя.
const CLOCK_DRIFT_MS: u64 = 5_000;
/// Короче — перезагрузка страницы или переход между вкладками.
const BRIEF_MS: u64 = 1_000;
/// Событий на попытку.
pub const MAX_EVENTS: u32 = 10_000;
/// Столько запрос мог идти до программы. Больше — скорее перевели часы компьютера.
const MAX_DELAY_MS: u64 = 30_000;
/// Столько страница ждёт ответа на запрос; потом шлёт заново.
const REQUEST_MS: u64 = 10_000;

/// Один уход со страницы.
#[derive(Debug, Clone, PartialEq)]
pub struct Leave {
    pub from: u64,
    /// None — ещё не вернулся.
    pub to: Option<u64>,
    pub ms: u64,
    /// Мог длиться и столько: счётчик страницы, возможно, стоял.
    pub max_ms: Option<u64>,
    pub clock_wrong: bool,
    /// Перезагрузка страницы, переход между вкладками.
    pub brief: bool,
    pub question_id: Option<String>,
}

pub fn attempt_end(attempt: &Attempt, work: &Work, now: u64) -> u64 {
    now.min(attempt.submitted_at.unwrap_or(now)).min(work.ended_at.unwrap_or(now))
}

/// Событие, как его шлёт страница. У страниц прежней версии подробностей нет.
#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PhoneEvent {
    #[serde(flatten)]
    pub event: ActivityEvent,
    /// Какая загрузка страницы: у каждой свой счётчик, у двух вкладок — разные.
    #[serde(default)]
    pub load: Option<String>,
    /// Монотонный счётчик страницы, мс: перевод часов на него не влияет.
    #[serde(default)]
    pub mono: Option<u64>,
    /// Какой вопрос был на экране.
    #[serde(default)]
    pub question: Option<String>,
}

impl From<ActivityEvent> for PhoneEvent {
    fn from(event: ActivityEvent) -> Self {
        Self { event, load: None, mono: None, question: None }
    }
}

/// Счётчик страницы в момент отправки: по нему видно, как давно было событие.
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct PageClock {
    #[serde(default)]
    pub load: Option<String>,
    #[serde(default)]
    pub mono: Option<u64>,
}

/// id загрузки и вопроса короткие; остальное — чужой мусор, хранить его незачем.
fn short(id: &Option<String>) -> Option<&str> {
    id.as_deref().filter(|v| !v.is_empty() && v.len() <= 100)
}

#[derive(Serialize, Debug, Clone, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ActivitySummary { pub count: u32, pub hidden_ms: u64, pub hidden: bool }

pub(crate) fn summary(leaves: &[Leave], attempt: &Attempt, work: &Work) -> ActivitySummary {
    ActivitySummary {
        count: leaves.len() as u32,
        hidden_ms: leaves.iter().map(|l| l.ms).sum(),
        hidden: leaves.iter().any(|l| l.to.is_none()) && attempt.status == AttemptStatus::InProgress && work.ended_at.is_none(),
    }
}

impl Journal {
    #[cfg(test)]
    pub fn record_activity(&self, attempt: &Attempt, _work: &Work, events: &[ActivityEvent], now: u64) -> AppResult<()> {
        let events: Vec<PhoneEvent> = events.iter().cloned().map(Into::into).collect();
        self.record_activity_until(attempt, &events, &PageClock::default(), None, now)
    }

    /// `Ok` — судьба каждого события решена, повторять пакет не нужно. Ошибка — не записано ничего.
    /// `until` — граница для погашенной подписи: события после сброса не принимаются.
    pub fn record_activity_until(&self, attempt: &Attempt, events: &[PhoneEvent], page: &PageClock, until: Option<u64>, now: u64) -> AppResult<()> {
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
            let limit = if until.is_some() { MAX_EVENTS / 2 } else { MAX_EVENTS };
            let mut added = 0;
            let mut settled = false;
            for sent in events {
                let event = &sent.event;
                // Решается по каждому событию: одно негодное не должно задерживать остальные.
                if event.id.is_empty() || event.id.len() > 100 { continue; }
                let existing: Option<(u64, bool)> = tx.query_row("SELECT COALESCE(reported_at, at), hidden FROM activity_events WHERE attempt_id = ?1 AND event_id = ?2", params![attempt.id, event.id], |r| Ok((r.get::<_, i64>(0)? as u64, r.get(1)?))).optional()?;
                if let Some((at, hidden)) = existing {
                    if at != event.at.min(i64::MAX as u64) || hidden != event.hidden { return Err(AppError::new("Событие уже сохранено с другими данными")); }
                    continue;
                }
                // Последнее место — для возврата: иначе последний уход длился бы до конца работы.
                if count + added >= limit - u32::from(event.hidden) { continue; }
                let named = i64::try_from(event.at).unwrap_or(i64::MAX);
                let (load, mono) = match (short(&sent.load), sent.mono.and_then(|m| i64::try_from(m).ok())) {
                    (Some(load), Some(mono)) => (Some(load), Some(mono)),
                    _ => (None, None),
                };
                let clock_is_wrong = event.at > now.saturating_add(5_000) || event.at.saturating_add(5_000) < attempt.started_at;
                let by_phone = (!clock_is_wrong).then(|| event.at.min(now).max(attempt.started_at));
                let by_counter = match (load, mono) {
                    (Some(load), Some(mono)) => {
                        if !settled && short(&page.load) == Some(load) {
                            self.settle_by_counter(&attempt.id, load, events, page, now)?;
                            settled = true;
                        }
                        self.place_by_counter(&attempt.id, load, mono, page, now)?
                    }
                    _ => None,
                };
                let at = match by_counter {
                    // Счётчик мог стоять, пока телефон спал: тогда событие было раньше, чем выходит по
                    // нему. После конца попытки такое событие пропало бы — верим часам.
                    // Но не раньше, чем насчитал счётчик от прежнего события: убежать вперёд он не может.
                    Some(at) if end.is_some_and(|end| at > end) => {
                        // Позже конца и по часам телефона — искать нечего.
                        if by_phone.is_some_and(|t| end.is_some_and(|end| t > end)) { continue; }
                        let floor: Option<i64> = tx.query_row(
                            "SELECT MAX(at + ?3 - mono) FROM activity_events WHERE attempt_id = ?1 AND load_id = ?2 AND mono <= ?3",
                            params![attempt.id, load, mono],
                            |r| r.get(0),
                        )?;
                        by_phone.unwrap_or(end.unwrap_or(now)).max(floor.unwrap_or(0) as u64)
                    }
                    Some(at) => {
                        // Прежняя загрузка: счётчик мог стоять во сне, а поправить его уже нечем. Он только
                        // отстаёт, поэтому более позднему времени телефона верим — до начала нынешней загрузки.
                        let slept = match (short(&page.load), page.mono) {
                            (Some(current), Some(sent)) if load != Some(current) => by_phone
                                .map(|t| t.min(now.saturating_sub(sent + 1)))
                                .filter(|t| *t > at + CLOCK_DRIFT_MS),
                            _ => None,
                        };
                        slept.unwrap_or(at).max(attempt.started_at)
                    }
                    None => {
                        // Прежняя загрузка кончилась раньше, чем началась нынешняя.
                        let latest = match (load, short(&page.load), page.mono) {
                            (Some(load), Some(current), Some(mono)) if load != current => now.saturating_sub(mono + 1).max(attempt.started_at),
                            _ => now,
                        };
                        // Когда было событие — неизвестно: берётся время получения. Если попытка уже
                        // закончена — её конец: иначе уход пропал бы молча.
                        let at = by_phone.unwrap_or_else(|| latest.min(end.unwrap_or(now)));
                        // Сдвинутое событие не должно обогнать те, что телефон назвал позже: иначе
                        // возврат окажется раньше ухода.
                        let moved: Option<i64> = if load.is_some() { None } else {
                            tx.query_row(
                                "SELECT MAX(at) FROM activity_events WHERE attempt_id = ?1 AND reported_at < ?2",
                                params![attempt.id, named],
                                |r| r.get(0),
                            )?
                        };
                        if end.is_some_and(|end| at > end) { continue; }
                        at.max(moved.unwrap_or(0) as u64)
                    }
                };
                // A late retry is allowed, but a finished attempt cannot accrue new time.
                if end.is_some_and(|end| at > end) { continue; }
                let reported = (at as i64 != named).then_some(named);
                tx.execute(
                    "INSERT INTO activity_events (attempt_id, event_id, at, hidden, reported_at, load_id, mono, question_id, received_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![attempt.id, event.id, at as i64, event.hidden, reported, load, mono, short(&sent.question), now as i64],
                )?;
                added += 1;
            }
            Ok(())
        })
    }

    /// Прежние события открытой страницы стоят позже, чем выходит по нынешнему пакету: их запрос дольше
    /// шёл по сети. Сдвиг у всего пакета один, поэтому хватает самого позднего события.
    fn settle_by_counter(&self, attempt_id: &str, load: &str, events: &[PhoneEvent], page: &PageClock, now: u64) -> AppResult<()> {
        let Some(sent) = page.mono else { return Ok(()) };
        let Some(mono) = events.iter().filter(|e| short(&e.load) == Some(load)).filter_map(|e| e.mono).filter(|m| *m <= sent).max() else {
            return Ok(());
        };
        let Ok(mono) = i64::try_from(mono) else { return Ok(()) };
        let at = now.saturating_sub(sent - mono as u64) as i64;
        self.conn().execute(
            "UPDATE activity_events SET reported_at = COALESCE(reported_at, at),
                 at = MAX(?4 - (?3 - mono), (SELECT started_at FROM attempts WHERE id = ?1))
             WHERE attempt_id = ?1 AND load_id = ?2 AND mono < ?3
               AND at > ?4 - (?3 - mono) AND at <= ?4 - (?3 - mono) + ?5",
            params![attempt_id, load, mono, at, MAX_DELAY_MS as i64],
        )?;
        Ok(())
    }

    /// Время события по счётчику страницы — в часах программы. None — опереться не на что.
    fn place_by_counter(&self, attempt_id: &str, load: &str, mono: i64, page: &PageClock, now: u64) -> AppResult<Option<u64>> {
        let own = short(&page.load) == Some(load);
        let near = |sql: &str| -> AppResult<Option<(i64, i64)>> {
            Ok(self.conn().query_row(sql, params![attempt_id, load, mono], |r| Ok((r.get(0)?, r.get(1)?))).optional()?)
        };
        let before = near("SELECT at, mono FROM activity_events WHERE attempt_id = ?1 AND load_id = ?2 AND mono <= ?3 ORDER BY mono DESC, at DESC LIMIT 1")?;
        let after = near("SELECT at, mono FROM activity_events WHERE attempt_id = ?1 AND load_id = ?2 AND mono > ?3 ORDER BY mono, at LIMIT 1")?;
        let at = match (page.mono, before, after) {
            // Страница ещё открыта и шлёт сама: событие было столько назад, сколько насчитал счётчик.
            (Some(sent), ..) if own => now.saturating_sub(sent.saturating_sub(mono as u64)) as i64,
            // Страницы уже нет: отсчёт от соседнего события той же загрузки.
            (_, Some((at, m)), _) => at.saturating_add(mono - m),
            (_, None, Some((at, m))) => at.saturating_sub(m - mono),
            _ => return Ok(None),
        };
        // Порядок внутри загрузки известен точно.
        let at = at.max(before.map_or(0, |b| b.0)).min(after.map_or(i64::MAX, |a| a.0)).min(now as i64);
        Ok(Some(at.max(0) as u64))
    }

    pub fn activity_summary(&self, attempt: &Attempt, work: &Work, now: u64) -> AppResult<ActivitySummary> {
        Ok(summary(&self.leaves(attempt, work, now)?, attempt, work))
    }

    /// Уходы со страницы по порядку. Незаконченный тянется до «сейчас» или до конца попытки.
    pub fn leaves(&self, attempt: &Attempt, work: &Work, now: u64) -> AppResult<Vec<Leave>> {
        let end = attempt_end(attempt, work, now);
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT at, hidden, reported_at, load_id, question_id, received_at, mono FROM activity_events WHERE attempt_id = ?1
             ORDER BY at, COALESCE(mono, 0), COALESCE(reported_at, at), event_id",
        )?;
        let events = stmt.query_map([&attempt.id], |r| {
            Ok((
                r.get::<_, i64>(0)? as u64,
                r.get::<_, bool>(1)?,
                r.get::<_, Option<i64>>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, Option<i64>>(5)?,
                r.get::<_, Option<i64>>(6)?,
            ))
        })?;
        let mut leaves: Vec<Leave> = Vec::new();
        // Открытый уход: его начало по телефону и сбито ли оно (для событий без счётчика).
        let mut open: Option<(i64, Option<i64>, Option<i64>)> = None;
        // Загрузка и счётчик, при которых начался уход.
        let mut left_page: Option<(Option<String>, Option<i64>)> = None;
        // Когда страница точно была на экране: по событиям, пришедшим раньше нынешнего пакета. Времена
        // внутри пакета отсчитаны одним счётчиком: стоял он — сбиты все.
        let mut seen = attempt.started_at;
        let mut last_shown: Option<(u64, Option<i64>)> = None;
        // События со сбитыми часами из одного пакета стоят на одном времени получения. Их уходы
        // вместе не длиннее промежутка от предыдущего времени до этого.
        let (mut group, mut group_from) = (attempt.started_at, attempt.started_at);
        let (mut from, mut spent) = (attempt.started_at, 0);
        // Вкладка, которую ученик видел последней. Скрытие другой вкладки — не уход.
        let mut shown: Option<Option<String>> = None;
        for event in events {
            let (at, hidden, reported, load, question_id, received, mono) = event?;
            if at > end { continue; }
            if !hidden {
                shown = Some(load.clone());
            } else if load.is_some() && shown.as_ref().is_some_and(|s| *s != load) {
                continue;
            }
            let said = reported.unwrap_or(at as i64);
            // Поправка на сбитые часы нужна только событиям без счётчика страницы.
            let shifted = reported.filter(|_| load.is_none());
            let at = at.max(attempt.started_at);
            if !hidden {
                if let Some((t, _)) = last_shown.filter(|(_, r)| *r != received) { seen = t; }
                last_shown = Some((at, received));
            }
            if at != group { (group_from, group) = (group, at); }
            match (hidden, open) {
                (true, None) => {
                    leaves.push(Leave { from: at, to: None, ms: end.saturating_sub(at), max_ms: None, clock_wrong: false, brief: false, question_id });
                    open = Some((said, shifted, received));
                    left_page = Some((load, mono));
                    if from != group_from { (from, spent) = (group_from, 0); }
                }
                (false, Some((left_said, left, left_received))) => {
                    let Some(leave) = leaves.last_mut() else { continue };
                    leave.to = Some(at);
                    leave.ms = match (left, shifted) {
                        // Часы сбиты у обоих событий: разность верна и тогда, но не длиннее, чем могло быть.
                        (Some(left), Some(back)) => {
                            let ms = (back.saturating_sub(left).max(0) as u64).min(at.saturating_sub(from).saturating_sub(spent));
                            spent += ms;
                            ms
                        }
                        _ => at.saturating_sub(leave.from),
                    };
                    let by_phone = said.saturating_sub(left_said);
                    // Счётчик и часы телефона согласны, а у программы вышло больше: возврат дольше шёл по сети.
                    if let (Some((left_load, Some(m))), Some(mono)) = (left_page.take(), mono) {
                        let counted = mono.saturating_sub(m).max(0) as u64;
                        if left_load == load && by_phone.abs_diff(counted as i64) < BRIEF_MS && leave.ms > counted && leave.ms - counted <= REQUEST_MS {
                            leave.ms = counted;
                            leave.to = Some(leave.from + counted);
                        }
                    }
                    leave.clock_wrong = by_phone.abs_diff(leave.ms as i64) > CLOCK_DRIFT_MS;
                    // Телефон называет больше: либо перевели часы, либо счётчик стоял во сне. Дольше, чем
                    // от последнего раза, когда страница была на экране, уход длиться не мог.
                    let limit = (by_phone.max(0) as u64).min(at.saturating_sub(seen));
                    // Об уходе программа узнала раньше, чем ученик вернулся: длительность она измерила сама.
                    // Но если начало расходится с часами телефона, его могли поставить по спавшему счётчику.
                    let measured = load.is_some()
                        && left_received.is_some_and(|t| t < at as i64)
                        && left_said.abs_diff(leave.from as i64) <= CLOCK_DRIFT_MS;
                    leave.brief = leave.ms < BRIEF_MS && (measured || by_phone.unsigned_abs() < BRIEF_MS);
                    leave.max_ms = (!measured && leave.clock_wrong && limit > leave.ms + CLOCK_DRIFT_MS).then_some(limit);
                    open = None;
                }
                (false, None) | (true, Some(_)) => {}
            }
        }
        Ok(leaves)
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

    /// Попытка с 100-й секунды и отправка событий, как её делает нынешняя страница.
    struct Phone { j: Journal, work: Work, attempt: Attempt }
    impl Phone {
        fn new() -> Self {
            let j = Journal::in_memory().unwrap();
            let lesson = j.start_lesson(LessonMode::Open, None, None, 1000).unwrap();
            let req = JoinRequest { lesson_id: lesson.id.clone(), student_id: None, name: Some("Тест Событий".into()), code: Some(lesson.join_code) };
            let participant = j.join_lesson(&req, 1000).unwrap().participant;
            let work = j.start_work(&lesson.id, &crate::works::tests::sample_doc(), None, &Default::default(), None, 2000).unwrap();
            let attempt = j.open_attempt(&work, &participant.id, 100_000).unwrap();
            Self { j, work, attempt }
        }
        /// `from` — загрузка и её счётчик в момент отправки, `now` — часы программы.
        fn send(&self, from: (&str, u64), now: u64, events: &[PhoneEvent]) {
            let page = PageClock { load: Some(from.0.into()), mono: Some(from.1) };
            self.j.record_activity_until(&self.attempt, events, &page, None, now).unwrap();
        }
        fn total(&self, now: u64) -> (u32, u64, bool) {
            let attempt = self.j.attempt(&self.work.id, &self.attempt.participant_id).unwrap().unwrap();
            let s = self.j.activity_summary(&attempt, &self.work, now).unwrap();
            (s.count, s.hidden_ms, s.hidden)
        }
    }
    fn sent(load: &str, mono: u64, at: u64, hidden: bool) -> PhoneEvent {
        let event = ActivityEvent { id: format!("{load}{mono}{hidden}"), at, hidden };
        PhoneEvent { event, load: Some(load.into()), mono: Some(mono), question: Some("q1".into()) }
    }

    /// Счётчик страницы 0 — это 100-я секунда по часам программы.
    #[test]
    fn phone_clock_does_not_change_the_length() {
        for shift in [0i64, 3_600_000, -90_000, -3_600_000] {
            let clock = |t: u64| t.saturating_add_signed(shift);
            // Со связью: уход виден сразу; часы перевели, пока страница была скрыта.
            let p = Phone::new();
            p.send(("a", 10_000), 110_000, &[sent("a", 10_000, 110_000, true)]);
            assert_eq!(p.total(112_000), (1, 2000, true));
            p.send(("a", 40_000), 140_000, &[sent("a", 40_000, clock(140_000), false)]);
            assert_eq!(p.total(200_000), (1, 30_000, false), "{shift}");
            // Без связи: всё пришло одним пакетом через минуту после возврата, в любом порядке и дважды.
            let p = Phone::new();
            let mut batch = vec![sent("a", 0, 100_000, false), sent("a", 10_000, 110_000, true), sent("a", 11_000, clock(111_000), false),
                sent("a", 20_000, clock(120_000), true), sent("a", 320_000, clock(420_000), false)];
            batch.reverse();
            p.send(("a", 380_000), 480_000, &batch);
            p.send(("a", 390_000), 490_000, &batch);
            assert_eq!(p.total(500_000), (2, 301_000, false), "{shift}");
        }
        let p = Phone::new();
        p.send(("a", 10_000), 110_000, &[sent("a", 10_000, 110_000, true)]);
        let row: (String, i64, String, i64) = p.j.conn()
            .query_row("SELECT load_id, mono, question_id, received_at FROM activity_events", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap();
        assert_eq!(row, ("a".into(), 10_000, "q1".into(), 110_000));
    }

    #[test]
    fn reload_keeps_the_leave() {
        for shift in [0u64, 3_600_000] {
            // Уход дошёл, страницу выгрузили, через минуту открыли заново: счётчик начался с нуля.
            let p = Phone::new();
            p.send(("a", 50_000), 150_000, &[sent("a", 50_000, 150_000 + shift, true)]);
            p.send(("b", 0), 210_000, &[sent("b", 0, 210_000 + shift, false)]);
            assert_eq!(p.total(300_000), (1, 60_000, false));
            // Уход без связи прислала уже новая загрузка: отсчёт от прежнего события той же страницы.
            let p = Phone::new();
            p.send(("a", 0), 100_000, &[sent("a", 0, 100_000, false)]);
            p.send(("b", 1000), 211_000, &[sent("a", 50_000, 150_000 + shift, true), sent("b", 0, 210_000 + shift, false)]);
            assert_eq!(p.total(300_000), (1, 60_000, false));
            // Опереться не на что, часы врут: уход всё равно виден и стоит до возврата.
            let p = Phone::new();
            p.send(("b", 1000), 211_000, &[sent("a", 50_000, 150_000 + shift, true), sent("b", 0, 210_000 + shift, false)]);
            assert_eq!(p.total(300_000).0, 1);
            assert!(!p.total(300_000).2);
        }
    }

    #[test]
    fn hidden_tab_is_not_a_leave_while_another_is_on_screen() {
        let p = Phone::new();
        p.send(("a", 0), 100_000, &[sent("a", 0, 100_000, false)]);
        // Открыта вторая вкладка: сначала показалась она, потом скрылась первая.
        p.send(("b", 0), 110_000, &[sent("b", 0, 110_000, false)]);
        p.send(("a", 10_100), 110_100, &[sent("a", 10_100, 110_100, true)]);
        assert_eq!(p.total(150_000), (0, 0, false));
        // Уход из видимой — уход; возврат в любую его заканчивает.
        p.send(("b", 40_000), 150_000, &[sent("b", 40_000, 150_000, true)]);
        p.send(("a", 60_000), 160_000, &[sent("a", 60_000, 160_000, false)]);
        assert_eq!(p.total(200_000), (1, 10_000, false));
    }

    /// Телефон спал без связи, счётчик стоял; работа за это время кончилась.
    #[test]
    fn leave_before_the_end_is_not_lost_when_the_counter_slept() {
        let p = Phone::new();
        p.send(("a", 0), 100_000, &[sent("a", 0, 100_000, false)]);
        p.j.submit_attempt(&p.work, &p.attempt, 200_000).unwrap();
        p.send(("a", 53_000), 400_000, &[sent("a", 50_000, 150_000, true), sent("a", 52_000, 399_000, false)]);
        assert_eq!(p.total(500_000), (1, 50_000, false));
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
