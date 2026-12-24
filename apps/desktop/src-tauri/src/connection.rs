//! Журнал связи: когда телефон ученика пропадал во время работы.
//! Наблюдает программа, а не страница: этот признак не зависит от рассказа телефона.
use crate::{error::AppResult, journal::Journal, now_ms, room::Room};
use rusqlite::params;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

/// Телефон отзывается каждые 3 с. Молчание короче — помехи Wi‑Fi, а не обрыв.
pub const GAP_AFTER_MS: u64 = 10_000;
/// Наблюдение само прерывалось дольше (компьютер спал, часы перевели): судить не о чем.
const MISSED_MS: u64 = 5_000;
/// Как часто сохранять длину открытого обрыва: после сбоя программы останется она.
const SAVE_EVERY_MS: u64 = 5_000;
/// Пропали с такой разницей — пропали вместе.
const TOGETHER_MS: u64 = 10_000;
/// Сколько помнить закрытый обрыв, чтобы отнести его к общему.
const RECENT_MS: u64 = 20_000;

struct Watched {
    participant_id: String,
    /// С какого времени за ним наблюдают: раньше — не известно ничего.
    since: u64,
}

struct Gap {
    id: i64,
    attempt_id: String,
    from: u64,
    saved: u64,
    /// None — обрыв ещё длится.
    closed: Option<u64>,
    common: bool,
}

#[derive(Default)]
pub struct ConnectionLog {
    last_tick: Option<u64>,
    watched: HashMap<String, Watched>,
    gaps: Vec<Gap>,
}

/// 7 из 10 и не меньше трёх — «почти все».
fn almost_all(n: usize, total: usize) -> bool {
    n >= 3 && n * 10 >= total * 7
}

impl Gap {
    /// Пропал заметно раньше этого времени и до сих пор не вернулся.
    fn before(&self, from: u64) -> bool {
        self.closed.is_none() && self.from + TOGETHER_MS < from
    }
}

impl ConnectionLog {
    /// Сколько учеников было на связи к этому времени: давно пропавшие о сбое сети не говорят ничего.
    fn online_before(&self, from: u64, working: usize) -> usize {
        working.saturating_sub(self.gaps.iter().filter(|g| g.before(from)).count())
    }

    /// `contacts` — когда программа последний раз слышала телефон участника. true — журнал изменился.
    pub fn tick(&mut self, journal: &Journal, contacts: &HashMap<String, u64>, now: u64) -> AppResult<bool> {
        journal.atomic(|| {
            let mut changed = false;
            // Наблюдение начато заново: чьи обрывы ещё открыты в журнале, оно не помнит.
            if self.last_tick.is_none() {
                changed |= journal.conn().execute("UPDATE connection_gaps SET open = 0 WHERE open = 1", [])? > 0;
            }
            if let Some(last) = self.last_tick.replace(now) {
                if now < last || now - last > MISSED_MS {
                    for gap in self.gaps.drain(..).filter(|g| g.closed.is_none()) {
                        close(journal, gap.id, last)?;
                        changed = true;
                    }
                    self.watched.clear();
                }
            }
            let working: HashMap<String, String> = journal
                .conn()
                .prepare(
                    "SELECT a.id, a.participant_id FROM attempts a
                     JOIN works w ON w.id = a.work_id JOIN participants p ON p.id = a.participant_id
                     WHERE a.status = 'in_progress' AND a.discarded = 0 AND w.ended_at IS NULL AND p.removed = 0",
                )?
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<Result<_, _>>()?;
            // Учитель сбросил телефон или попытку продолжил другой: прежний отсчёт не годится.
            self.watched.retain(|attempt, w| working.get(attempt) == Some(&w.participant_id));
            for (attempt, participant) in &working {
                self.watched
                    .entry(attempt.clone())
                    .or_insert_with(|| Watched { participant_id: participant.clone(), since: now });
            }

            for gap in self.gaps.iter_mut().filter(|g| g.closed.is_none()) {
                let heard = self.watched.get(&gap.attempt_id).map(|w| heard(w, contacts, now));
                match heard {
                    Some(heard) if heard <= gap.from => {
                        if now - gap.saved >= SAVE_EVERY_MS {
                            journal.conn().execute("UPDATE connection_gaps SET ended_at = ?2 WHERE id = ?1", params![gap.id, now as i64])?;
                            gap.saved = now;
                        }
                    }
                    // Телефон отозвался — или работа кончилась, и дальше следить незачем.
                    _ => {
                        let end = heard.unwrap_or(now);
                        close(journal, gap.id, end)?;
                        gap.closed = Some(end);
                        changed = true;
                    }
                }
            }
            for (attempt, w) in &self.watched {
                let from = heard(w, contacts, now);
                if now - from < GAP_AFTER_MS || self.gaps.iter().any(|g| g.closed.is_none() && &g.attempt_id == attempt) {
                    continue;
                }
                journal.conn().execute(
                    "INSERT INTO connection_gaps (attempt_id, started_at, ended_at, open) VALUES (?1, ?2, ?3, 1)",
                    params![attempt, from as i64, now as i64],
                )?;
                let id = journal.conn().last_insert_rowid();
                self.gaps.push(Gap { id, attempt_id: attempt.clone(), from, saved: now, closed: None, common: false });
                changed = true;
            }

            // Пропали почти все сразу — сбой сети, а не поступок ученика.
            for i in 0..self.gaps.len() {
                let from = self.gaps[i].from;
                let together = |g: &Gap| g.from.abs_diff(from) <= TOGETHER_MS;
                if !self.gaps[i].common && almost_all(self.gaps.iter().filter(|g| together(g)).count(), self.online_before(from, working.len())) {
                    journal.conn().execute("UPDATE connection_gaps SET common = 1 WHERE id = ?1", params![self.gaps[i].id])?;
                    self.gaps[i].common = true;
                    changed = true;
                }
            }
            // Сеть вернулась, почти все на связи, а этот телефон — нет: дальше это уже его обрыв.
            let back: Vec<i64> = self
                .gaps
                .iter()
                .filter(|g| g.closed.is_none() && g.common)
                .filter(|g| {
                    let away = self.gaps.iter().filter(|o| o.closed.is_none() && !o.before(g.from)).count();
                    away * 3 <= self.online_before(g.from, working.len())
                })
                .map(|g| g.id)
                .collect();
            if !back.is_empty() {
                for gap in self.gaps.iter_mut().filter(|g| back.contains(&g.id)) {
                    close(journal, gap.id, now)?;
                    gap.closed = Some(now);
                    if let Some(w) = self.watched.get_mut(&gap.attempt_id) {
                        w.since = now;
                    }
                    changed = true;
                }
            }
            self.gaps.retain(|g| g.closed.is_none_or(|t| now.saturating_sub(t) < RECENT_MS));
            Ok(changed)
        })
    }
}

fn heard(w: &Watched, contacts: &HashMap<String, u64>, now: u64) -> u64 {
    contacts.get(&w.participant_id).copied().unwrap_or(0).max(w.since).min(now)
}

fn close(journal: &Journal, id: i64, at: u64) -> AppResult<()> {
    journal
        .conn()
        .execute("UPDATE connection_gaps SET ended_at = MAX(started_at, ?2), open = 0 WHERE id = ?1", params![id, at as i64])?;
    Ok(())
}

pub async fn watcher(journal: Arc<Journal>, room: Arc<Room>) {
    let mut log = ConnectionLog::default();
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    loop {
        tick.tick().await;
        match log.tick(&journal, &room.contacts(), now_ms()) {
            Ok(true) => room.notify_teacher(),
            Ok(false) => {}
            // Записать не вышло: память и журнал могли разойтись, наблюдение начинается заново.
            Err(e) => {
                eprintln!("журнал связи: {e}");
                log = ConnectionLog::default();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lessons::{JoinRequest, LessonMode};
    use crate::works::Work;

    struct Class {
        j: Journal,
        work: Work,
        ids: Vec<String>,
        log: ConnectionLog,
        contacts: HashMap<String, u64>,
        now: u64,
    }
    impl Class {
        fn new(n: usize) -> Self {
            let j = Journal::in_memory().unwrap();
            let lesson = j.start_lesson(LessonMode::Open, None, None, 1000).unwrap();
            let work = j.start_work(&lesson.id, &crate::works::tests::sample_doc(), None, &Default::default(), None, 2000).unwrap();
            let ids: Vec<String> = (0..n)
                .map(|i| {
                    let name = ["Анна", "Борис", "Вера", "Глеб", "Дина"][i];
                    let req = JoinRequest { lesson_id: lesson.id.clone(), student_id: None, name: Some(format!("Ученик {name}")), code: Some(lesson.join_code.clone()) };
                    let id = j.join_lesson(&req, 1000).unwrap().participant.id;
                    j.open_attempt(&work, &id, 3000).unwrap();
                    id
                })
                .collect();
            Self { j, work, ids, log: Default::default(), contacts: HashMap::new(), now: 100_000 }
        }
        /// Столько секунд на связи только названные.
        fn run(&mut self, seconds: u64, online: &[usize]) {
            for _ in 0..seconds {
                self.now += 1000;
                for &i in online {
                    self.contacts.insert(self.ids[i].clone(), self.now);
                }
                self.log.tick(&self.j, &self.contacts, self.now).unwrap();
            }
        }
        /// (ученик, секунд, общий сбой, ещё длится)
        fn gaps(&self) -> Vec<(usize, u64, bool, bool)> {
            let conn = self.j.conn();
            let mut stmt = conn
                .prepare("SELECT a.participant_id, g.ended_at - g.started_at, g.common, g.open FROM connection_gaps g JOIN attempts a ON a.id = g.attempt_id ORDER BY g.started_at, g.id")
                .unwrap();
            let mut rows: Vec<_> = stmt
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as u64 / 1000, r.get(2)?, r.get(3)?)))
                .unwrap()
                .map(|r| r.map(|(p, s, c, o)| (self.ids.iter().position(|x| *x == p).unwrap(), s, c, o)).unwrap())
                .collect();
            rows.sort();
            rows
        }
    }

    #[test]
    fn a_gap_starts_at_the_last_contact_and_survives_restart() {
        let mut c = Class::new(4);
        c.run(5, &[0, 1, 2, 3]);
        c.run(9, &[1, 2, 3]);
        assert_eq!(c.gaps(), []);
        c.run(31, &[1, 2, 3]);
        assert_eq!(c.gaps(), [(0, 40, false, true)]);
        c.run(5, &[0, 1, 2, 3]);
        assert_eq!(c.gaps(), [(0, 41, false, false)]);
        // Работа кончилась посреди обрыва — дальше он не растёт.
        c.run(20, &[0, 2, 3]);
        c.j.end_work(&c.work.id, c.now).unwrap();
        c.run(60, &[]);
        assert_eq!(c.gaps(), [(0, 41, false, false), (1, 21, false, false)]);
    }

    #[test]
    fn everyone_gone_is_a_network_failure() {
        let mut c = Class::new(5);
        c.run(5, &[0, 1, 2, 3, 4]);
        c.run(2, &[1, 2, 3, 4]);
        c.run(3, &[3, 4]);
        c.run(30, &[4]);
        assert!(c.gaps().iter().all(|g| g.2) && c.gaps().len() == 4);
        // Сеть вернулась, четвёртый — нет: дальше это его собственный обрыв.
        c.run(40, &[0, 1, 2, 4]);
        let own: Vec<_> = c.gaps().into_iter().filter(|g| !g.2).collect();
        assert_eq!(own.len(), 1);
        assert!(own[0].0 == 3 && own[0].1 >= 35 && own[0].3);
        // Двое из пяти — ещё не сбой.
        let mut c = Class::new(5);
        c.run(5, &[0, 1, 2, 3, 4]);
        c.run(20, &[2, 3, 4]);
        assert_eq!(c.gaps(), [(0, 20, false, true), (1, 20, false, true)]);
    }

    #[test]
    fn those_gone_earlier_do_not_hide_a_network_failure() {
        let mut c = Class::new(5);
        c.run(5, &[0, 1, 2, 3, 4]);
        c.run(60, &[2, 3, 4]);
        c.run(30, &[]);
        assert_eq!(c.gaps().iter().map(|g| g.2).collect::<Vec<_>>(), [false, false, true, true, true]);
        // Двое вернулись, третий — нет: это уже его обрыв, хотя первых двоих всё ещё нет.
        c.run(30, &[2, 3]);
        assert!(c.gaps().iter().any(|g| g.0 == 4 && !g.2 && g.3));
    }

    #[test]
    fn a_new_watch_closes_forgotten_gaps() {
        let mut c = Class::new(2);
        c.run(5, &[0, 1]);
        c.run(20, &[1]);
        assert_eq!(c.gaps(), [(0, 20, false, true)]);
        c.log = Default::default();
        c.run(5, &[0, 1]);
        assert!(c.gaps().len() == 1 && !c.gaps()[0].3);
    }

    #[test]
    fn sleep_restart_and_reset_blame_nobody() {
        let mut c = Class::new(2);
        c.run(5, &[0, 1]);
        // Компьютер спал час.
        c.now += 3_600_000;
        c.run(1, &[]);
        c.run(5, &[0, 1]);
        assert_eq!(c.gaps(), []);
        // Программу перезапустили: наблюдение начинается заново.
        c.now += 60_000;
        (c.log, c.contacts) = Default::default();
        c.run(5, &[]);
        c.run(5, &[0, 1]);
        assert_eq!(c.gaps(), []);
        // Часы компьютера перевели назад.
        c.now -= 600_000;
        c.run(3, &[]);
        c.run(5, &[0, 1]);
        assert_eq!(c.gaps(), []);
        // Учитель сбросил телефон: пока ученик не вернулся, следить не за кем.
        c.j.remove_participant(&c.ids[0]).unwrap();
        c.run(60, &[1]);
        assert_eq!(c.gaps(), []);
    }
}
