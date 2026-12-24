//! Эпизоды: что учитель видит об отсутствии ученика. Складываются из рассказа телефона
//! (уходы со страницы) и наблюдения программы (обрывы связи).
use crate::activity::{attempt_end, summary, ActivitySummary, MAX_EVENTS};
use crate::connection::GAP_AFTER_MS;
use crate::error::AppResult;
use crate::journal::Journal;
use crate::resets::ResetBreak;
use crate::signals::Signal;
use crate::works::{Attempt, AttemptStatus, Work};
use rusqlite::{params, OptionalExtension};
use serde::Serialize;

/// Признак в стольких мс от ухода относится к нему.
const NEAR_MS: u64 = 2_000;
const MIN_BLUR_MS: u64 = 1_000;
const BRIEF_LIST: usize = 20;
/// Проверка интернета идёт сразу после возврата; ответ, доклад и первые секунды связи — вот столько.
const INTERNET_MS: u64 = 15_000;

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
    /// Во время отсутствия или сразу после него у телефона был интернет.
    pub internet: bool,
    /// Время, названное телефоном, расходится со счётчиком: часы сбиты или телефон спал.
    pub clock_wrong: bool,
    /// Уходы внутри эпизода: пока не было связи, их могло быть несколько.
    pub leaves: u32,
    pub longest_ms: u64,
    /// Номера вопросов на экране в начале уходов, как их видел ученик.
    pub questions: Vec<u32>,
}

impl Episode {
    /// Уход и обрыв пересеклись. Два ухода подряд без обрыва между ними — разные эпизоды.
    fn touches(&self, next: &Episode) -> bool {
        (self.offline_ms.is_some() || next.offline_ms.is_some()) && self.ended_at.is_none_or(|t| t >= next.started_at)
    }

    fn join(&mut self, next: Episode) {
        let sum = |a: Option<u64>, b: Option<u64>| a.map_or(b, |a| Some(a + b.unwrap_or(0)));
        self.hidden_max_ms = match (self.hidden_max_ms, next.hidden_max_ms) {
            (None, None) => None,
            (a, b) => sum(a.or(self.hidden_ms), b.or(next.hidden_ms)),
        };
        self.hidden_ms = sum(self.hidden_ms, next.hidden_ms);
        self.offline_ms = sum(self.offline_ms, next.offline_ms);
        self.ended_at = self.ended_at.zip(next.ended_at).map(|(a, b)| a.max(b));
        self.internet |= next.internet;
        self.clock_wrong |= next.clock_wrong;
        self.leaves += next.leaves;
        self.longest_ms = self.longest_ms.max(next.longest_ms);
        for q in next.questions {
            if !self.questions.contains(&q) {
                self.questions.push(q);
            }
        }
    }
}

#[derive(Serialize, Debug, Clone, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Watch {
    /// Уходы со страницы, без коротких.
    pub leaves: u32,
    pub hidden_ms: u64,
    /// Самый долгий уход.
    pub longest_ms: u64,
    /// Предел событий исчерпан: новые уходы не записываются.
    pub full: bool,
    /// Длительность каких-то уходов известна неточно.
    pub approximate: bool,
    /// Короткие уходы: перезагрузка, переход между вкладками.
    pub short: u32,
    /// Обрывы, которые уходом со страницы не объясняются, и их длительность за вычетом уходов.
    pub gaps: u32,
    pub offline_ms: u64,
    /// Сбой сети: связь пропала почти у всех сразу.
    pub network_ms: u64,
    /// Сейчас: страница скрыта / нет связи — с какого времени.
    pub hidden_since: Option<u64>,
    pub offline_since: Option<u64>,
    /// Когда у телефона был интернет.
    pub internet: Vec<Signal>,
    /// По порядку, без коротких.
    pub episodes: Vec<Episode>,
    /// Возможно, окно поверх страницы: слабый признак, никуда не засчитан.
    pub blurs: Vec<Signal>,
    /// Учитель сбрасывал подпись, пока работа шла.
    pub resets: Vec<ResetBreak>,
}

impl Watch {
    /// Для пульта и журнала: итоги полные, списки — только последние.
    pub fn brief(mut self) -> Self {
        fn last<T>(list: &mut Vec<T>) {
            list.drain(..list.len().saturating_sub(BRIEF_LIST));
        }
        last(&mut self.episodes);
        last(&mut self.internet);
        last(&mut self.blurs);
        self
    }
}

impl Journal {
    pub fn watch(&self, attempt: &Attempt, work: &Work, now: u64) -> AppResult<Watch> {
        Ok(self.activity_and_watch(attempt, work, now)?.1)
    }

    /// Сводка уходов и наблюдение вместе: для пульта уходы разбираются один раз.
    pub fn activity_and_watch(&self, attempt: &Attempt, work: &Work, now: u64) -> AppResult<(ActivitySummary, Watch)> {
        // Соединение не отпускаем: события и обрывы — из одного состояния журнала.
        let _held = self.conn();
        // За сброшенным телефоном программа больше не следит.
        let removed: Option<i64> =
            self.conn().query_row("SELECT removed_at FROM participants WHERE id = ?1 AND removed = 1", [&attempt.participant_id], |r| r.get(0)).optional()?.flatten();
        let work_end = attempt_end(attempt, work, now);
        let asked_at = now;
        let now = removed.map_or(now, |t| now.min(t as u64).max(attempt.started_at));
        let end = attempt_end(attempt, work, now);
        let running = removed.is_none() && attempt.status == AttemptStatus::InProgress && work.ended_at.is_none();
        let found = self.leaves(attempt, work, now)?;
        // Сводка уходов считается по тот же миг, что и раньше, — без учёта сброса.
        let activity = if now == asked_at { summary(&found, attempt, work) } else { self.activity_summary(attempt, work, asked_at)? };
        let still_hidden = found.last().filter(|l| l.to.is_none()).map(|l| l.from);
        // Короткий уход обрыва не объясняет и сам эпизодом не считается.
        let short = found.iter().filter(|l| l.brief).count() as u32;
        let mut episodes: Vec<Episode> = found
            .into_iter()
            .filter(|l| !l.brief)
            .map(|l| Episode {
                started_at: l.from,
                ended_at: l.to.or((!running).then_some(end)),
                hidden_ms: Some(l.ms),
                hidden_max_ms: l.max_ms,
                offline_ms: None,
                internet: false,
                clock_wrong: l.clock_wrong,
                leaves: 1,
                longest_ms: l.ms,
                questions: l
                    .question_id
                    .and_then(|id| attempt.question_order.iter().position(|q| *q == id))
                    .map(|i| i as u32 + 1)
                    .into_iter()
                    .collect(),
            })
            .collect();
        let gaps: Vec<(u64, u64, bool, bool)> = self
            .conn()
            .prepare("SELECT started_at, ended_at, open, common FROM connection_gaps WHERE attempt_id = ?1 ORDER BY started_at, id")?
            .query_map(params![attempt.id], |r| Ok((r.get::<_, i64>(0)? as u64, r.get::<_, i64>(1)? as u64, r.get(2)?, r.get(3)?)))?
            .collect::<Result<_, _>>()?;
        // Страница скрыта, и телефон замолчал до самого конца: точно известно только время до обрыва.
        if let Some(e) = episodes.last_mut().filter(|e| still_hidden == Some(e.started_at)) {
            // Одно молчание бывает записано несколькими обрывами подряд: общий сбой кончился, а этот
            // телефон не вернулся. Идём от последнего назад по цепочке.
            let mut silent: Option<u64> = None;
            for (from, to, open, _) in gaps.iter().rev() {
                if silent.map_or(*open || to + NEAR_MS >= end, |next| to + NEAR_MS >= next) {
                    silent = Some(silent.map_or(*from, |s| s.min(*from)));
                }
            }
            // Обрыв начался раньше ухода — значит, об уходе телефон сообщил уже после него.
            if let Some(from) = silent.filter(|from| *from < end && from + NEAR_MS >= e.started_at) {
                e.hidden_max_ms = e.hidden_ms;
                e.hidden_ms = Some(from.saturating_sub(e.started_at));
                e.longest_ms = from.saturating_sub(e.started_at);
            }
        }
        let mut watch = Watch { hidden_since: still_hidden.filter(|_| running), short, ..Default::default() };
        for e in &episodes {
            watch.leaves += 1;
            watch.hidden_ms += e.hidden_ms.unwrap_or(0);
            watch.longest_ms = watch.longest_ms.max(e.hidden_ms.unwrap_or(0));
            watch.approximate |= e.hidden_max_ms.is_some();
        }
        let leaves = episodes.len();
        for (from, to, open, common) in gaps {
            let open = open && running;
            let (from, to) = (from.max(attempt.started_at), if open { end } else { to.min(end) });
            if from >= to {
                continue;
            }
            if open {
                watch.offline_since = Some(from);
            }
            if common {
                watch.network_ms += to - from;
                continue;
            }
            // Сколько телефон молчал, пока страница, по его же словам, была на экране.
            let explained: u64 = episodes[..leaves]
                .iter()
                .map(|e| {
                    let back = e.ended_at.unwrap_or(end);
                    // Уход мог начаться раньше, чем насчитал счётчик.
                    let left = e.hidden_max_ms.map_or(e.started_at, |ms| back.saturating_sub(ms).min(e.started_at));
                    back.min(to).saturating_sub(left.max(from))
                })
                .sum();
            let alone = (to - from).saturating_sub(explained);
            watch.offline_ms += alone;
            if alone >= GAP_AFTER_MS || explained == 0 {
                watch.gaps += 1;
            }
            episodes.push(Episode {
                started_at: from,
                ended_at: (!open).then_some(to),
                hidden_ms: None,
                hidden_max_ms: None,
                offline_ms: Some(to - from),
                internet: false,
                clock_wrong: false,
                leaves: 0,
                longest_ms: 0,
                questions: vec![],
            });
        }
        // Фокус пропал рядом с уходом — это часть ухода. Показывается только то, что им не объясняется.
        watch.blurs = self.signals(attempt, "focus")?;
        for s in &mut watch.blurs {
            let to = s.started_at + s.ms;
            let explained: u64 = episodes[..leaves]
                .iter()
                .map(|e| (e.ended_at.unwrap_or(end) + NEAR_MS).min(to).saturating_sub(e.started_at.saturating_sub(NEAR_MS).max(s.started_at)))
                .sum();
            s.ms = s.ms.saturating_sub(explained);
        }
        watch.blurs.retain(|s| s.ms >= MIN_BLUR_MS);
        episodes.sort_by_key(|e| e.started_at);
        watch.internet = self.signals(attempt, "internet")?;
        for e in &mut episodes {
            let until = e.ended_at.unwrap_or(end).saturating_add(INTERNET_MS);
            e.internet = watch.internet.iter().any(|s| s.started_at <= until && s.started_at + s.ms >= e.started_at);
        }
        for e in episodes {
            match watch.episodes.last_mut() {
                Some(last) if last.touches(&e) => last.join(e),
                _ => watch.episodes.push(e),
            }
        }
        let events: u32 =
            self.conn().query_row("SELECT COUNT(*) FROM activity_events WHERE attempt_id = ?1", [&attempt.id], |r| r.get(0))?;
        watch.full = events >= MAX_EVENTS - 1;
        watch.resets = self.reset_breaks(attempt, work_end)?;
        Ok((activity, watch))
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
            self.send_late(sent, &events, sent);
        }
        /// То же, но запрос дошёл в `arrived` секунд.
        fn send_late(&self, sent: u64, events: &[PhoneEvent], arrived: u64) {
            let page = PageClock { load: Some("a".into()), mono: Some(sent * 1000) };
            self.j.record_activity_until(&self.attempt, events, &page, None, 100_000 + arrived * 1000).unwrap();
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
            Episode { started_at: 110_000, ended_at: Some(124_000), hidden_ms: Some(14_000), hidden_max_ms: None, offline_ms: None, internet: false, clock_wrong: false, leaves: 1, longest_ms: 14_000, questions: vec![2] }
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
        assert_eq!(w.network_ms, 60_000);
        // Обрыв, который ещё длится.
        p.gap(290, 295, true, false);
        let w = p.watch(310);
        assert_eq!((w.offline_since, w.episodes[2].offline_ms, w.episodes[2].ended_at), (Some(390_000), Some(20_000), None));
    }

    #[test]
    fn short_leave_does_not_hide_a_long_gap() {
        // Три секунды в настройках — и четверть часа без связи.
        let p = Phone::new();
        p.send(1000, &[(0.0, 0, false), (10.0, 0, true), (13.0, 0, false), (950.0, 0, true), (950.4, 0, false)]);
        p.gap(11, 911, false, false);
        p.gap(940, 980, false, false);
        let w = p.watch(1000);
        assert_eq!((w.leaves, w.short, w.gaps, w.offline_ms), (1, 1, 2, 938_000));
        assert_eq!(w.episodes.iter().map(|e| (e.hidden_ms, e.offline_ms)).collect::<Vec<_>>(), [(Some(3000), Some(900_000)), (None, Some(40_000))]);
        // Два ухода внутри одного обрыва — один эпизод.
        let p = Phone::new();
        p.send(60, &[(0.0, 0, false), (10.0, 0, true), (20.0, 0, false), (30.0, 0, true), (40.0, 0, false)]);
        p.gap(5, 45, false, false);
        let w = p.watch(60);
        assert_eq!((w.leaves, w.gaps, w.offline_ms, w.episodes.len()), (2, 1, 20_000, 1));
        assert_eq!((w.episodes[0].hidden_ms, w.episodes[0].offline_ms, w.episodes[0].ended_at), (Some(20_000), Some(40_000), Some(145_000)));
        assert_eq!((w.episodes[0].leaves, w.episodes[0].longest_ms, &w.episodes[0].questions), (2, 10_000, &vec![2]));
    }

    #[test]
    fn silence_after_a_leave_is_a_range() {
        // Скрыта на 10-й секунде, с 12-й телефон молчит.
        let p = Phone::new();
        p.send(10, &[(0.0, 0, false), (10.0, 0, true)]);
        p.gap(12, 20, true, false);
        let w = p.watch(610);
        assert_eq!((w.leaves, w.hidden_ms, w.longest_ms, w.approximate, w.gaps), (1, 2000, 2000, true, 0));
        assert_eq!((w.episodes[0].hidden_ms, w.episodes[0].hidden_max_ms, w.episodes[0].ended_at), (Some(2000), Some(600_000), None));
        // Телефон снова на связи, а страница всё ещё скрыта: молчание кончилось, время известно.
        p.j.conn().execute("UPDATE connection_gaps SET ended_at = 400000, open = 0", []).unwrap();
        let w = p.watch(610);
        assert_eq!((w.hidden_ms, w.approximate), (600_000, false));
        // Подпись сбросили: дальше время не растёт.
        p.j.conn().execute("UPDATE participants SET removed = 1, removed_at = 500000", []).unwrap();
        let w = p.watch(900);
        assert_eq!((w.hidden_ms, w.hidden_since, w.episodes[0].ended_at), (390_000, None, Some(500_000)));
    }

    #[test]
    fn silence_recorded_in_parts_is_one_silence() {
        let p = Phone::new();
        p.send(11, &[(0.0, 0, false), (10.0, 0, true)]);
        p.gap(12, 300, false, true); // общий сбой кончился, а телефон не вернулся
        p.gap(300, 600, true, false);
        let w = p.watch(600);
        assert_eq!((w.episodes[0].hidden_ms, w.episodes[0].hidden_max_ms), (Some(2_000), Some(590_000)));
    }

    #[test]
    fn gap_that_began_before_the_leave_does_not_blur_it() {
        let p = Phone::new();
        p.gap(50, 199, false, false);
        p.send(200, &[(0.0, 0, false), (100.0, 0, true)]);
        let w = p.watch(200);
        assert_eq!((w.hidden_ms, w.approximate), (100_000, false));
    }

    #[test]
    fn return_is_accepted_after_the_limit() {
        let p = Phone::new();
        p.j.conn()
            .execute(
                "WITH RECURSIVE n(i) AS (SELECT 0 UNION ALL SELECT i + 1 FROM n WHERE i < 9998)
                 INSERT INTO activity_events (attempt_id, event_id, at, hidden) SELECT ?1, 'e' || i, 100000 + i, (i + 1) % 2 FROM n",
                [&p.attempt.id],
            )
            .unwrap();
        assert!(p.watch(20).hidden_since.is_some());
        p.send(40, &[(30.0, 0, false), (35.0, 0, true), (36.0, 0, false)]);
        let w = p.watch(60);
        assert_eq!((w.full, w.hidden_since), (true, None));
        assert_eq!(p.j.conn().query_row("SELECT COUNT(*) FROM activity_events", [], |r| r.get::<_, u32>(0)).unwrap(), 10_000);
    }

    #[test]
    fn slow_network_does_not_shorten_a_leave() {
        let p = Phone::new();
        p.send(1, &[(0.0, 0, false)]);
        let hide = PhoneEvent {
            event: ActivityEvent { id: "h".into(), at: 110_000, hidden: true },
            load: Some("a".into()),
            mono: Some(10_000),
            question: None,
        };
        p.send_late(10, &[hide.clone()], 15);
        p.send(16, &[(16.0, 0, false)]);
        let w = p.watch(20);
        assert_eq!((w.leaves, w.hidden_ms, w.short), (1, 6000, 0));
        // Дольше шёл возврат.
        let q = Phone::new();
        q.send(10, &[(0.0, 0, false), (10.0, 0, true)]);
        q.send(11, &[]);
        let back = PhoneEvent {
            event: ActivityEvent { id: "b".into(), at: 110_500, hidden: false },
            load: Some("a".into()),
            mono: Some(10_500),
            question: None,
        };
        q.send_late(11, &[back], 17);
        let w = q.watch(20);
        assert_eq!((w.leaves, w.short, w.hidden_since), (0, 1, None));
        // Повтор уже сдвинутого события принимается как прежний.
        p.send_late(17, &[hide], 17);
        assert_eq!(p.watch(20).hidden_ms, 6000);
    }

    /// Событие: загрузка, счётчик, время по часам телефона (секунды от начала попытки).
    fn event(load: &str, mono: f64, clock: f64, hidden: bool) -> PhoneEvent {
        let ms = |s: f64| (s * 1000.0) as u64;
        PhoneEvent {
            event: ActivityEvent { id: format!("{load}{mono}{hidden}"), at: 100_000 + ms(clock), hidden },
            load: Some(load.into()),
            mono: Some(ms(mono)),
            question: None,
        }
    }

    #[test]
    fn sleeping_phone_gives_a_range_even_if_the_leave_came_before_the_return() {
        // Ушёл на 10-й секунде без связи, телефон спал; «скрыто» дошло на 305-й, вернулся на 327-й.
        let p = Phone::new();
        let send = |events: &[PhoneEvent], mono: u64, now: u64| {
            let page = PageClock { load: Some("a".into()), mono: Some(mono) };
            p.j.record_activity_until(&p.attempt, events, &page, None, 100_000 + now * 1000).unwrap();
        };
        send(&[event("a", 0.0, 0.0, false)], 0, 0);
        send(&[event("a", 10.0, 10.0, true)], 10_000, 305);
        send(&[event("a", 32.0, 327.0, false)], 32_000, 327);
        p.gap(10, 305, false, false);
        let w = p.watch(400);
        assert_eq!((w.episodes[0].hidden_ms, w.episodes[0].hidden_max_ms, w.approximate), (Some(22_000), Some(317_000), true));
        // Обрыв на то же время уходом объяснён: дважды отсутствие не считается.
        assert_eq!((w.leaves, w.gaps, w.offline_ms, w.episodes.len()), (1, 0, 0, 1));
    }

    #[test]
    fn reload_after_sleep_keeps_the_long_leave_in_its_place() {
        // Экран заблокирован на 10-й секунде, счётчик стоял до 310-й; на 320-й — перезагрузка без связи.
        let p = Phone::new();
        let send = |events: &[PhoneEvent], load: &str, mono: u64, now: u64| {
            let page = PageClock { load: Some(load.into()), mono: Some(mono) };
            p.j.record_activity_until(&p.attempt, events, &page, None, 100_000 + now * 1000).unwrap();
        };
        send(&[event("a", 0.0, 0.0, false)], "a", 0, 0);
        send(&[event("a", 10.0, 10.0, true)], "a", 10_000, 10);
        send(&[event("a", 10.3, 310.0, false), event("a", 20.3, 320.0, true), event("b", 0.0, 320.5, false)], "b", 4_500, 325);
        let w = p.watch(400);
        assert_eq!((w.leaves, w.hidden_ms, w.short, w.approximate), (1, 300_000, 1, false));
        assert_eq!((w.episodes[0].started_at, w.episodes[0].ended_at), (110_000, Some(410_000)));
    }

    #[test]
    fn exhausted_limit_is_visible_and_the_dashboard_gets_a_short_list() {
        let p = Phone::new();
        p.j.conn()
            .execute(
                "WITH RECURSIVE n(i) AS (SELECT 0 UNION ALL SELECT i + 1 FROM n WHERE i < 9999)
                 INSERT INTO activity_events (attempt_id, event_id, at, hidden) SELECT ?1, 'e' || i, 100000 + i * 2000, i % 2 FROM n",
                [&p.attempt.id],
            )
            .unwrap();
        let w = p.watch(30_000);
        assert_eq!((w.full, w.leaves, w.episodes.len(), w.longest_ms > 2000), (true, 5000, 5000, true));
        let b = w.brief();
        assert_eq!((b.leaves, b.episodes.len(), b.episodes[19].ended_at), (5000, 20, None));
    }

    #[test]
    fn clock_set_back_does_not_erase_the_last_leave() {
        let p = Phone::new();
        p.send(30, &[(0.0, 100, false), (30.0, 100, true)]);
        p.j.submit_attempt(&p.work, &p.attempt, 220_000).unwrap();
        p.send(140, &[(140.0, 0, false)]);
        let w = p.watch(200);
        assert_eq!((w.leaves, w.hidden_ms, w.short), (1, 90_000, 0));
    }

    #[test]
    fn open_gap_ends_when_the_program_restarts() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("journal.db");
        let mut p = Phone::new();
        p.gap(10, 40, true, false);
        p.j.conn().execute("VACUUM INTO ?1", [path.to_str().unwrap()]).unwrap();
        assert_eq!(p.watch(100).offline_ms, 90_000);
        p.j = Journal::open(&path).unwrap();
        let w = p.watch(100);
        assert_eq!((w.offline_ms, w.offline_since, w.gaps), (30_000, None, 1));
    }

    #[test]
    fn lost_focus_is_a_weak_sign_and_is_not_counted() {
        use crate::signals::PhoneSignal;
        let p = Phone::new();
        p.send(60, &[(0.0, 0, false), (30.0, 0, true), (40.0, 0, false)]);
        let focus = |id: &str, s: u64, ms: u64| PhoneSignal {
            id: id.into(), kind: "focus".into(), at: 0, ms, load: "a".into(), mono: s * 1000, question: Some(p.attempt.question_order[0].clone()),
        };
        let page = |s: u64| PageClock { load: Some("a".into()), mono: Some(s * 1000) };
        let record = |list: &[PhoneSignal], s: u64| p.j.record_signals(&p.attempt, list, &page(s), None, 100_000 + s * 1000).unwrap();
        let unknown = PhoneSignal { kind: "other".into(), ..focus("x", 1, 1) };
        // Второй — перед самым уходом: он и есть уход.
        record(&[focus("f1", 5, 2000), focus("f2", 29, 1000), unknown], 60);
        record(&[focus("f1", 5, 7000)], 61);
        record(&[focus("f1", 5, 3000)], 62);
        let w = p.watch(70);
        assert_eq!(w.blurs, [Signal { started_at: 105_000, ms: 7000, question: Some(1) }]);
        assert_eq!((w.leaves, w.hidden_ms, w.gaps, w.episodes.len()), (1, 10_000, 0, 1));
        // Окно держали поверх долго и только потом ушли: остаток виден.
        record(&[focus("f5", 11, 18_000)], 63);
        assert_eq!(p.watch(70).blurs[1].ms, 17_000);
        p.j.conn().execute("DELETE FROM phone_signals WHERE signal_id = 'f5'", []).unwrap();
        // После сдачи признаки не копятся.
        p.j.submit_attempt(&p.work, &p.attempt, 180_000).unwrap();
        record(&[focus("f3", 85, 2000), focus("f4", 75, 60_000)], 200);
        assert_eq!(p.watch(300).blurs.iter().map(|s| s.ms).collect::<Vec<_>>(), [7000, 5000]);
    }

    #[test]
    fn internet_is_shown_alone_and_next_to_a_leave() {
        use crate::signals::PhoneSignal;
        let p = Phone::new();
        p.send(200, &[(0.0, 0, false), (30.0, 0, true), (40.0, 0, false), (150.0, 0, true), (160.0, 0, false)]);
        let found = |id: &str, s: u64, ms: u64| PhoneSignal {
            id: id.into(), kind: "internet".into(), at: 0, ms, load: "a".into(), mono: s * 1000, question: None,
        };
        let page = PageClock { load: Some("a".into()), mono: Some(200_000) };
        let url = "https://a.test";
        p.j.conn().execute("UPDATE works SET settings = json_set(settings, '$.probeUrl', ?1)", [url]).unwrap();
        assert!(!p.j.internet_check_worked(url, 300_000).unwrap());
        p.j.record_signals(&p.attempt, &[found("i1", 42, 20_000)], &page, None, 300_000).unwrap();
        let w = p.watch(210);
        assert_eq!(w.episodes.iter().map(|e| e.internet).collect::<Vec<_>>(), [true, false]);
        assert_eq!(w.internet.iter().map(|s| (s.started_at, s.ms)).collect::<Vec<_>>(), [(142_000, 20_000)]);
        assert_eq!((w.leaves, w.blurs.len()), (2, 0));
        assert!(p.j.internet_check_worked(url, 300_000).unwrap() && !p.j.internet_check_worked("https://b.test", 300_000).unwrap());
        // Удача в тот же миг, что и отправка, не теряется; сразу после сдачи — не принимается.
        p.j.record_signals(&p.attempt, &[found("i2", 200, 0)], &page, None, 300_000).unwrap();
        assert_eq!(p.watch(210).internet.len(), 2);
        p.j.submit_attempt(&p.work, &p.attempt, 300_000).unwrap();
        p.j.record_signals(&p.attempt, &[found("i3", 200, 0)], &page, None, 300_001).unwrap();
        assert_eq!(p.watch(210).internet.len(), 2);
        // Сброшенный телефон не занимает весь запас, один вид не вытесняет другой.
        let p = Phone::new();
        let many = |n: usize| (0..100).map(|i| PhoneSignal { kind: "focus".into(), ..found(&format!("{n}-{i}"), 10, 2000) }).collect::<Vec<_>>();
        for n in 0..12 {
            p.j.record_signals(&p.attempt, &many(n), &page, Some(290_000), 300_000).unwrap();
        }
        assert_eq!(p.j.signals(&p.attempt, "focus").unwrap().len(), 250);
        for n in 20..32 {
            p.j.record_signals(&p.attempt, &many(n), &page, None, 300_000).unwrap();
        }
        p.j.record_signals(&p.attempt, &[found("i", 100, 0)], &page, None, 300_000).unwrap();
        assert_eq!((p.j.signals(&p.attempt, "focus").unwrap().len(), p.j.signals(&p.attempt, "internet").unwrap().len()), (1000, 1));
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
        // Два ухода одним пакетом, во втором счётчик стоял: предел считается не от первого возврата.
        let p = Phone::new();
        p.send(100, &[(0.0, 0, false), (30.0, 0, true), (35.0, 0, false), (40.0, 0, true), (41.0, 39, false)]);
        assert_eq!(p.watch(110).episodes[1].hidden_max_ms, Some(40_000));
        // Об уходе узнали сразу: часы врут, но длительность программа измерила сама.
        let p = Phone::new();
        p.send(1800, &[(0.0, 0, false), (1800.0, 0, true)]);
        p.send(1806, &[(1806.0, 3600, false)]);
        let e = p.watch(1810).episodes.remove(0);
        assert_eq!((e.hidden_ms, e.hidden_max_ms, e.clock_wrong), (Some(6000), None, true));
        // Счётчик стоял почти весь уход: в короткие он не попадает.
        let p = Phone::new();
        p.send(120, &[(0.0, 0, false), (20.0, 0, true), (20.3, 5, false)]);
        let w = p.watch(130);
        assert_eq!((w.leaves, w.short), (1, 0));
        // Часы перевели назад: длительность известна по счётчику, часам веры нет.
        let p = Phone::new();
        p.send(120, &[(0.0, 100, false), (20.0, 100, true), (24.0, 0, false)]);
        let e = p.watch(130).episodes.remove(0);
        assert_eq!((e.hidden_ms, e.hidden_max_ms, e.clock_wrong), (Some(4000), None, true));
    }
}
