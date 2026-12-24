//! Эпизоды: что учитель видит об отсутствии ученика. Складываются из рассказа телефона
//! (уходы со страницы) и наблюдения программы (обрывы связи).
use crate::activity::attempt_end;
use crate::error::AppResult;
use crate::journal::Journal;
use crate::works::{Attempt, AttemptStatus, Work};
use rusqlite::params;
use serde::Serialize;

/// Короче — перезагрузка страницы или переход между вкладками: считается отдельно.
const SHORT_LEAVE_MS: u64 = 1_000;

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Episode {
    pub started_at: u64,
    /// None — ещё длится.
    pub ended_at: Option<u64>,
    /// Сколько страница была скрыта — по телефону. None — телефон об уходе не сообщал, был только обрыв.
    pub hidden_ms: Option<u64>,
    /// Уход мог длиться и столько: точного времени программа не знает.
    pub hidden_max_ms: Option<u64>,
    /// Сколько не было связи — по наблюдению программы.
    pub offline_ms: Option<u64>,
    /// Время, названное телефоном, расходится со счётчиком: часы сбиты или телефон спал.
    pub clock_wrong: bool,
    /// Номер вопроса на экране, как его видел ученик.
    pub question: Option<u32>,
}

impl Episode {
    fn short(&self) -> bool {
        self.ended_at.is_some()
            && self.offline_ms.is_none()
            && self.hidden_max_ms.or(self.hidden_ms).is_some_and(|ms| ms < SHORT_LEAVE_MS)
    }
}

#[derive(Serialize, Debug, Clone, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Watch {
    /// Уходы со страницы, без коротких.
    pub leaves: u32,
    pub hidden_ms: u64,
    /// Длительность каких-то уходов известна неточно.
    pub approximate: bool,
    /// Короткие уходы: перезагрузка, переход между вкладками.
    pub short: u32,
    /// Обрывы связи без ухода со страницы.
    pub gaps: u32,
    pub offline_ms: u64,
    /// Сейчас: страница скрыта / нет связи — с какого времени.
    pub hidden_since: Option<u64>,
    pub offline_since: Option<u64>,
    /// По порядку, без коротких.
    pub episodes: Vec<Episode>,
}

impl Journal {
    pub fn watch(&self, attempt: &Attempt, work: &Work, now: u64) -> AppResult<Watch> {
        // Соединение не отпускаем: события и обрывы — из одного состояния журнала.
        let _held = self.conn();
        let end = attempt_end(attempt, work, now);
        let running = attempt.status == AttemptStatus::InProgress && work.ended_at.is_none();
        let found = self.leaves(attempt, work, now)?;
        let still_hidden = found.last().filter(|l| l.to.is_none()).map(|l| l.from);
        let mut episodes: Vec<Episode> = found
            .into_iter()
            .map(|l| Episode {
                started_at: l.from,
                ended_at: l.to.or((!running).then_some(end)),
                hidden_ms: Some(l.ms),
                hidden_max_ms: l.max_ms,
                offline_ms: None,
                clock_wrong: l.clock_wrong,
                question: l
                    .question_id
                    .and_then(|id| attempt.question_order.iter().position(|q| *q == id))
                    .map(|i| i as u32 + 1),
            })
            .collect();
        let gaps: Vec<(u64, u64, bool)> = self
            .conn()
            .prepare("SELECT started_at, ended_at, open FROM connection_gaps WHERE attempt_id = ?1 AND common = 0 ORDER BY started_at, id")?
            .query_map(params![attempt.id], |r| Ok((r.get::<_, i64>(0)? as u64, r.get::<_, i64>(1)? as u64, r.get(2)?)))?
            .collect::<Result<_, _>>()?;
        let mut watch = Watch::default();
        let leaves = episodes.len();
        for (from, to, open) in gaps {
            let open = open && running;
            let (from, to) = (from.max(attempt.started_at), if open { end } else { to.min(end) });
            if from >= to {
                continue;
            }
            let ms = to - from;
            if open {
                watch.offline_since = Some(from);
            }
            // Пересёкся с уходом — тот же эпизод: ушёл, и телефон замолчал.
            match episodes[..leaves].iter_mut().find(|e| e.started_at <= to && e.ended_at.is_none_or(|t| t >= from)) {
                Some(e) => {
                    e.started_at = e.started_at.min(from);
                    e.ended_at = if open { None } else { e.ended_at.map(|t| t.max(to)) };
                    *e.offline_ms.get_or_insert(0) += ms;
                }
                None => {
                    watch.gaps += 1;
                    watch.offline_ms += ms;
                    episodes.push(Episode {
                        started_at: from,
                        ended_at: (!open).then_some(to),
                        hidden_ms: None,
                        hidden_max_ms: None,
                        offline_ms: Some(ms),
                        clock_wrong: false,
                        question: None,
                    });
                }
            }
        }
        if running {
            watch.hidden_since = still_hidden;
        }
        let all = episodes.len();
        episodes.retain(|e| !e.short());
        watch.short = (all - episodes.len()) as u32;
        for e in episodes.iter().filter(|e| e.hidden_ms.is_some()) {
            watch.leaves += 1;
            watch.hidden_ms += e.hidden_ms.unwrap_or(0);
            watch.approximate |= e.hidden_max_ms.is_some();
        }
        episodes.sort_by_key(|e| e.started_at);
        watch.episodes = episodes;
        Ok(watch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity::{ActivityEvent, PageClock, PhoneEvent};
    use crate::lessons::{JoinRequest, LessonMode};

    /// Попытка с 100-й секунды; счётчик страницы 0 — тоже 100-я секунда.
    struct Phone {
        j: Journal,
        work: Work,
        attempt: Attempt,
    }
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
        /// (счётчик в секундах, сдвиг часов в секундах, скрыта) — всё одним пакетом в `sent` секунд.
        fn send(&self, sent: u64, events: &[(f64, u64, bool)]) {
            let question = self.attempt.question_order[1].clone();
            let events: Vec<_> = events
                .iter()
                .map(|&(s, shift, hidden)| {
                    let mono = (s * 1000.0) as u64;
                    let event = ActivityEvent { id: format!("{mono}{hidden}"), at: 100_000 + mono + shift * 1000, hidden };
                    PhoneEvent { event, load: Some("a".into()), mono: Some(mono), question: Some(question.clone()) }
                })
                .collect();
            let page = PageClock { load: Some("a".into()), mono: Some(sent * 1000) };
            self.j.record_activity_until(&self.attempt, &events, &page, None, 100_000 + sent * 1000).unwrap();
        }
        fn gap(&self, from: u64, to: u64, open: bool, common: bool) {
            self.j
                .conn()
                .execute(
                    "INSERT INTO connection_gaps (attempt_id, started_at, ended_at, open, common) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![self.attempt.id, (100_000 + from * 1000) as i64, (100_000 + to * 1000) as i64, open, common],
                )
                .unwrap();
        }
        fn watch(&self, now: u64) -> Watch {
            let attempt = self.j.attempt(&self.work.id, &self.attempt.participant_id).unwrap().unwrap();
            self.j.watch(&attempt, &self.work, 100_000 + now * 1000).unwrap()
        }
    }

    #[test]
    fn leave_shows_length_and_question_and_short_ones_are_apart() {
        let p = Phone::new();
        p.send(60, &[(0.0, 0, false), (10.0, 0, true), (24.0, 0, false), (30.0, 0, true), (30.4, 0, false), (50.0, 0, true)]);
        let w = p.watch(65);
        assert_eq!((w.leaves, w.hidden_ms, w.short, w.gaps, w.hidden_since), (2, 29_000, 1, 0, Some(150_000)));
        assert_eq!(
            w.episodes[0],
            Episode { started_at: 110_000, ended_at: Some(124_000), hidden_ms: Some(14_000), hidden_max_ms: None, offline_ms: None, clock_wrong: false, question: Some(2) }
        );
        assert_eq!(w.episodes[1].ended_at, None);
        // Сдал: эпизод кончился вместе с работой.
        p.j.submit_attempt(&p.work, &p.attempt, 170_000).unwrap();
        let w = p.watch(500);
        assert_eq!((w.hidden_since, w.episodes[1].ended_at, w.episodes[1].hidden_ms), (None, Some(170_000), Some(20_000)));
    }

    #[test]
    fn gap_and_leave_are_one_episode_and_a_lone_gap_is_neutral() {
        let p = Phone::new();
        p.send(100, &[(0.0, 0, false), (10.0, 0, true), (50.0, 0, false)]);
        p.gap(12, 49, false, false);
        p.gap(60, 100, false, false);
        p.gap(200, 260, false, true); // сбой сети
        let w = p.watch(300);
        assert_eq!((w.leaves, w.hidden_ms, w.gaps, w.offline_ms), (1, 40_000, 1, 40_000));
        assert_eq!(w.episodes.iter().map(|e| (e.hidden_ms, e.offline_ms)).collect::<Vec<_>>(), [(Some(40_000), Some(37_000)), (None, Some(40_000))]);
        // Обрыв, который ещё длится.
        p.gap(290, 295, true, false);
        let w = p.watch(310);
        assert_eq!((w.offline_since, w.episodes[2].offline_ms, w.episodes[2].ended_at), (Some(390_000), Some(20_000), None));
    }

    #[test]
    fn wrong_clock_gives_a_range_not_a_guess() {
        // Ушёл на 4 с по счётчику, а часы ушли вперёд на 60 с: телефон спал или часы перевели.
        let p = Phone::new();
        p.send(120, &[(0.0, 0, false), (100.0, 0, true), (104.0, 60, false)]);
        let w = p.watch(130);
        assert!(w.approximate && w.episodes[0].clock_wrong);
        assert_eq!((w.episodes[0].hidden_ms, w.episodes[0].hidden_max_ms), (Some(4000), Some(64_000)));
        // Больше, чем прошло с последнего раза на экране, не называется.
        let p = Phone::new();
        p.send(120, &[(0.0, 0, false), (20.0, 0, true), (24.0, 3600, false)]);
        assert_eq!(p.watch(130).episodes[0].hidden_max_ms, Some(24_000));
        // Часы перевели назад: длительность известна по счётчику, часам веры нет.
        let p = Phone::new();
        p.send(120, &[(0.0, 100, false), (20.0, 100, true), (24.0, 0, false)]);
        let e = p.watch(130).episodes.remove(0);
        assert_eq!((e.hidden_ms, e.hidden_max_ms, e.clock_wrong), (Some(4000), None, true));
    }
}
