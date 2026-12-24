//! Комната урока: кто из учеников на связи, рассылка событий на телефоны
//! и то, что видят учитель и ученик.

use crate::error::AppResult;
use crate::journal::Journal;
use crate::lessons::{Lesson, LessonMode, Participant};
use crate::works::{AttemptProgress, AttemptStatus, CodeTarget, Work};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::sync::broadcast;

/// Событие для телефонов. Получив любое, телефон перечитывает своё состояние.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RoomEvent {
    /// Просто перечитать состояние (например, телефон пропустил часть событий).
    Refresh,
    /// Кто-то занял имя: перечитать состояние тем, кто ещё выбирает. Подписанным не отправляется.
    #[serde(rename = "refresh")]
    NameTaken,
    LessonStarted,
    LessonEnded,
    WorkStarted,
    WorkEnded,
    /// Учитель добавил время.
    TimeChanged,
    /// Учитель открыл результаты.
    ResultsReleased,
    /// Учитель сбросил подпись ученика — телефон возвращается к выбору имени.
    Kicked {
        #[serde(rename = "participantId")]
        participant_id: String,
    },
    /// Учитель нажал «Проснись!»: телефон показывает «НЕ СПИ!» пару секунд.
    /// Рассылается всем, откликается только тот, чей participantId.
    WakeUp {
        #[serde(rename = "participantId")]
        participant_id: String,
    },
}

/// Событие Tauri для окна учителя: состав или статусы комнаты изменились.
pub const TEACHER_EVENT: &str = "lesson-changed";

/// Телефон без WebSocket (старый браузер, прокси) опрашивает сервер каждые ~3 с.
/// Если запросов не было дольше — считаем, что связь пропала.
const POLL_ONLINE_WINDOW: Duration = Duration::from_secs(8);

/// Окно учителя узнаёт об изменениях не чаще: класс отвечает десятки раз в секунду,
/// а на каждое событие пульт перечитывается целиком.
const TELL_EVERY: Duration = Duration::from_millis(500);

pub struct Room {
    tx: broadcast::Sender<RoomEvent>,
    /// Число открытых соединений по участнику (у ученика может быть открыто несколько вкладок).
    online: Mutex<HashMap<String, usize>>,
    /// Время последнего запроса состояния от участника (запасной путь без WebSocket).
    polled: Mutex<HashMap<String, Instant>>,
    /// Когда программа последний раз слышала телефон (часы программы) — для журнала связи.
    contacts: Mutex<HashMap<String, u64>>,
    /// Подтвердили, что телефон подготовлен. Живёт в памяти: после перезапуска телефон повторит.
    ready: Mutex<HashSet<String>>,
    /// Очередь пакетов с уходами одного участника.
    turns: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// Очередь на одно место к потоку, который сообщает окну учителя об изменениях.
    changed: Option<mpsc::SyncSender<()>>,
}

type TellTeacher = Box<dyn Fn() + Send + Sync>;

impl Room {
    pub fn new(app: Option<AppHandle>) -> Arc<Self> {
        Self::with_teacher(app.map(|app| -> TellTeacher {
            Box::new(move || {
                let _ = app.emit(TEACHER_EVENT, ());
            })
        }))
    }

    pub fn turn(&self, participant_id: &str) -> Arc<tokio::sync::Mutex<()>> {
        self.turns.lock().unwrap().entry(participant_id.into()).or_default().clone()
    }

    pub(crate) fn with_teacher(tell_teacher: Option<TellTeacher>) -> Arc<Self> {
        let changed = tell_teacher.map(|tell| {
            let (changed, wait) = mpsc::sync_channel(1);
            // Первое изменение — сразу; пришедшие за паузу дадут одно событие после неё.
            std::thread::spawn(move || {
                while wait.recv().is_ok() {
                    tell();
                    std::thread::sleep(TELL_EVERY);
                }
            });
            changed
        });
        let (tx, _) = broadcast::channel(64);
        Arc::new(Self {
            tx,
            online: Mutex::new(HashMap::new()),
            polled: Mutex::new(HashMap::new()),
            contacts: Mutex::new(HashMap::new()),
            ready: Mutex::new(HashSet::new()),
            turns: Mutex::new(HashMap::new()),
            changed,
        })
    }

    pub fn subscribe(&self) -> broadcast::Receiver<RoomEvent> {
        self.tx.subscribe()
    }

    /// Отправить событие всем телефонам и обновить окно учителя.
    pub fn broadcast(&self, event: RoomEvent) {
        // Подписи кончившегося урока больше не нужны: иначе списки росли бы до закрытия программы.
        if matches!(event, RoomEvent::LessonEnded) {
            self.ready.lock().unwrap_or_else(|e| e.into_inner()).clear();
            self.contacts.lock().unwrap_or_else(|e| e.into_inner()).clear();
        }
        let _ = self.tx.send(event);
        self.notify_teacher();
    }

    pub fn notify_teacher(&self) {
        if let Some(changed) = &self.changed {
            // Место занято — о нём уже скажут, и окно прочитает состояние позже этого изменения.
            let _ = changed.try_send(());
        }
    }

    fn online(&self) -> std::sync::MutexGuard<'_, HashMap<String, usize>> {
        self.online.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Телефон отозвался: сообщением, ответом на ping или запросом.
    pub fn heard(&self, participant_id: &str) {
        self.contacts.lock().unwrap_or_else(|e| e.into_inner()).insert(participant_id.to_string(), crate::now_ms());
    }

    pub fn set_ready(&self, participant_id: &str) {
        if self.ready.lock().unwrap_or_else(|e| e.into_inner()).insert(participant_id.to_string()) {
            self.notify_teacher();
        }
    }

    pub fn is_ready(&self, participant_id: &str) -> bool {
        self.ready.lock().unwrap_or_else(|e| e.into_inner()).contains(participant_id)
    }

    pub fn contacts(&self) -> HashMap<String, u64> {
        self.contacts.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn connected(&self, participant_id: &str) {
        self.heard(participant_id);
        *self.online().entry(participant_id.to_string()).or_default() += 1;
        self.notify_teacher();
    }

    pub fn disconnected(&self, participant_id: &str) {
        {
            let mut online = self.online();
            if let Some(n) = online.get_mut(participant_id) {
                *n = n.saturating_sub(1);
                if *n == 0 {
                    online.remove(participant_id);
                }
            }
        }
        self.notify_teacher();
    }

    /// Телефон запросил своё состояние — он на связи, даже если WebSocket недоступен.
    pub fn polled(&self, participant_id: &str) {
        let was_online = self.is_online(participant_id);
        self.heard(participant_id);
        self.polled
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(participant_id.to_string(), Instant::now());
        if !was_online {
            self.notify_teacher();
        }
    }

    pub fn is_online(&self, participant_id: &str) -> bool {
        self.online().contains_key(participant_id)
            || self
                .polled
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(participant_id)
                .is_some_and(|t| t.elapsed() < POLL_ONLINE_WINDOW)
    }
}

// ── Что видит учитель ────────────────────────────────────────────────────

#[derive(Serialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Presence {
    /// Ещё не подключился (только в именном режиме).
    Absent,
    /// Страница открыта, связь есть.
    Online,
    /// Подписался, но связь пропала (заблокирован экран, закрыта вкладка).
    Offline,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RosterEntry {
    pub student_id: Option<String>,
    pub participant_id: Option<String>,
    pub name: String,
    pub presence: Presence,
    /// Работа ученика среди работ на пульте: начатая или выданная ему.
    pub work_id: Option<String>,
    /// Прогресс по этой работе.
    pub progress: Option<AttemptProgress>,
    /// Сколько раз учитель напоминал ученику («Проснись!») за урок.
    pub warnings: u32,
    pub warnings_shown: Option<u32>,
    /// Ученик подтвердил, что телефон подготовлен к работе.
    pub ready: bool,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct LessonView {
    pub lesson: Lesson,
    /// Работы на пульте: идущие одновременно (или последние завершённые) — по порядку запуска.
    pub works: Vec<Work>,
    pub entries: Vec<RosterEntry>,
    /// Проверка интернета; None — выключена.
    pub internet: Option<InternetCheck>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct InternetCheck {
    /// Проверка хоть раз сработала: иначе «ни у кого нет» может значить «адрес не отвечает».
    pub confirmed: bool,
    /// У скольких из начавших работу за всё её время был замечен интернет.
    pub found: usize,
    pub of: usize,
}

pub fn lesson_view(journal: &Journal, room: &Room) -> AppResult<Option<LessonView>> {
    let Some(lesson) = journal.active_lesson()? else {
        return Ok(None);
    };
    let participants = journal.participants(&lesson.id)?;
    let works = journal.current_batch(&lesson.id)?;
    let mut progress: Vec<(String, AttemptProgress)> = Vec::new();
    for w in &works {
        progress.extend(journal.work_progress(w)?.into_iter().map(|p| (w.id.clone(), p)));
    }
    let lesson_works = journal.lesson_works(&lesson.id)?;
    let mut started = journal.started_works(&lesson.id)?;
    // Работа каждого подписавшегося — та же, что видит его телефон, если она на пульте.
    let mut work_of: HashMap<String, String> = HashMap::new();
    for p in &participants {
        if let Some(w) = crate::works::pick_work(&lesson_works, &started.remove(&p.id).unwrap_or_default(), p) {
            if works.iter().any(|x| x.id == w.id) {
                work_of.insert(p.id.clone(), w.id.clone());
            }
        }
    }
    let progress_of = |pid: &str| {
        let wid = work_of.get(pid)?;
        progress.iter().find(|(w, p)| w == wid && p.participant_id == pid).map(|(_, p)| p.clone())
    };
    let presence = |p: &Participant| {
        if room.is_online(&p.id) {
            Presence::Online
        } else {
            Presence::Offline
        }
    };
    let entry = |p: &Participant| RosterEntry {
        student_id: p.student_id.clone(),
        participant_id: Some(p.id.clone()),
        name: p.name.clone(),
        presence: presence(p),
        work_id: work_of.get(&p.id).cloned(),
        progress: progress_of(&p.id),
        warnings: p.warnings,
        warnings_shown: p.warnings_shown,
        ready: room.is_ready(&p.id),
    };

    let entries = match (lesson.mode, lesson.class_id.as_deref()) {
        (LessonMode::Named, Some(class_id)) => {
            // Весь класс по алфавиту: кто подключился — со статусом, остальные — «не подключился».
            let mut entries: Vec<RosterEntry> = journal
                .students(class_id)?
                .into_iter()
                .map(|s| match participants.iter().find(|p| p.student_id.as_deref() == Some(&s.id)) {
                    Some(p) => entry(p),
                    None => RosterEntry {
                        // Не подключился, но работа может быть уже выдана ему по списку.
                        work_id: works
                            .iter()
                            .find(|w| w.ended_at.is_none() && w.assignees.as_ref().is_some_and(|l| l.contains(&s.id)))
                            .map(|w| w.id.clone()),
                        student_id: Some(s.id),
                        participant_id: None,
                        name: s.name,
                        presence: Presence::Absent,
                        progress: None,
                        warnings: 0,
                        warnings_shown: None,
                        ready: false,
                    },
                })
                .collect();
            // Ученик мог быть удалён из класса во время урока — всё равно показываем.
            let orphans: Vec<RosterEntry> = participants
                .iter()
                .filter(|p| !entries.iter().any(|e| e.participant_id.as_deref() == Some(&p.id)))
                .map(entry)
                .collect();
            entries.extend(orphans);
            entries
        }
        _ => participants.iter().map(entry).collect(),
    };
    let checked: Vec<&AttemptProgress> = entries
        .iter()
        .filter(|e| works.iter().any(|w| Some(&w.id) == e.work_id.as_ref() && w.settings.probe().is_some()))
        .filter_map(|e| e.progress.as_ref())
        .collect();
    // У каждой работы свой сайт. Важны идущие; подтверждено — только если срабатывали все.
    let probed = |running: bool| -> HashSet<&str> {
        works.iter().filter(|w| !running || w.ended_at.is_none()).filter_map(|w| w.settings.probe()).collect()
    };
    let sites = Some(probed(true)).filter(|s| !s.is_empty()).unwrap_or_else(|| probed(false));
    let internet = if !sites.is_empty() {
        let now = crate::now_ms();
        let mut confirmed = true;
        for url in sites {
            confirmed &= journal.internet_check_worked(url, now)?;
        }
        Some(InternetCheck {
            confirmed,
            found: checked.iter().filter(|p| !p.watch.internet.is_empty()).count(),
            of: checked.len(),
        })
    } else {
        None
    };
    Ok(Some(LessonView { lesson, works, entries, internet }))
}

// ── Что видит ученик ────────────────────────────────────────────────────

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PublicLesson {
    pub id: String,
    pub mode: LessonMode,
    pub class_name: Option<String>,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Me {
    pub participant_id: String,
    pub name: String,
    /// Номер «Проснись!», которое телефон ещё не показал (пропало при обрыве связи).
    pub wake: Option<u32>,
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RosterChoice {
    pub student_id: String,
    pub name: String,
    pub taken: bool,
}

/// Работа глазами ученика: без вопросов (их выдаёт /api/work/open).
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct StudentWork {
    pub id: String,
    pub title: String,
    /// Работа идёт (можно отвечать).
    pub active: bool,
    pub deadline_at: Option<u64>,
    /// Состояние попытки ученика; None — ещё не открывал.
    pub my_status: Option<AttemptStatus>,
    /// Ученику уже можно посмотреть свой результат (GET /api/work/result).
    pub results_available: bool,
    /// Когда ученик увидит результат — чтобы телефон знал, что пообещать.
    pub results: crate::works::ResultsPolicy,
    /// Можно сохранить разбор картинкой.
    pub allow_download: bool,
    /// Работа сдана, но учитель ещё проверяет развёрнутые ответы.
    pub pending_review: bool,
    /// Ответы, пришедшие после конца работы и не вошедшие в балл.
    pub late_answers: u32,
    /// Адрес проверки интернета, пока работа идёт.
    pub probe_url: Option<String>,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct StudentState {
    pub lesson: Option<PublicLesson>,
    pub me: Option<Me>,
    /// Список класса для выбора себя — только в именном режиме и пока ученик не подписан.
    pub roster: Option<Vec<RosterChoice>>,
    /// Идущая работа или последняя, в которой ученик участвовал.
    pub work: Option<StudentWork>,
    /// Урок идёт, но код в адресе устарел или его нет — нужно отсканировать QR заново.
    pub need_code: bool,
    /// Время программы — телефон сверяет по нему таймер.
    pub server_now: u64,
}

pub fn student_state(journal: &Journal, token: Option<&str>, code: Option<&str>, now: u64) -> AppResult<StudentState> {
    let Some(lesson) = journal.active_lesson()? else {
        return Ok(StudentState { lesson: None, me: None, roster: None, work: None, need_code: false, server_now: now });
    };
    let me = match token {
        Some(t) => journal.participant_by_token(t)?.filter(|p| p.lesson_id == lesson.id),
        None => None,
    };
    // Подписанному ученику код больше не нужен; новому — только с актуальным QR.
    let target = if me.is_none() { journal.code_target(&lesson, code)? } else { None };
    if me.is_none() && target.is_none() {
        return Ok(StudentState {
            lesson: Some(PublicLesson { id: lesson.id, mode: lesson.mode, class_name: lesson.class_name }),
            me: None,
            roster: None,
            work: None,
            need_code: true,
            server_now: now,
        });
    }
    let roster = match (&me, lesson.mode, lesson.class_id.as_deref()) {
        (None, LessonMode::Named, Some(class_id)) => {
            let participants = journal.participants(&lesson.id)?;
            // По QR работы — только ученики, которым она выдана.
            let mut students = journal.students(class_id)?;
            if let Some(CodeTarget::Work(w)) = &target {
                let mut open = Vec::new();
                for s in students {
                    if journal.work_open_to(w, &s.id)? {
                        open.push(s);
                    }
                }
                students = open;
            }
            Some(
                students
                    .into_iter()
                    .map(|s| RosterChoice {
                        taken: participants.iter().any(|p| p.student_id.as_deref() == Some(&s.id)),
                        student_id: s.id,
                        name: s.name,
                    })
                    .collect(),
            )
        }
        _ => None,
    };
    let work = match &me {
        Some(p) => student_work(journal, p)?,
        None => None,
    };
    let me = match me {
        Some(p) => Some(Me { wake: journal.pending_warning(&p)?, participant_id: p.id, name: p.name }),
        None => None,
    };
    Ok(StudentState {
        lesson: Some(PublicLesson { id: lesson.id, mode: lesson.mode, class_name: lesson.class_name }),
        me,
        roster,
        work,
        need_code: false,
        server_now: now,
    })
}

fn student_work(journal: &Journal, p: &Participant) -> AppResult<Option<StudentWork>> {
    // Завершённые работы, в которых ученик не участвовал, work_for не возвращает.
    let Some((work, active)) = journal.work_for(p)? else { return Ok(None) };
    let attempt = journal.attempt(&work.id, &p.id)?;
    let my_status = attempt.as_ref().map(|a| a.status);
    let results_available = attempt.as_ref().is_some_and(|a| crate::reports::results_available(&work, a))
        && !crate::reports::twin_running(journal, &work)?;
    let pending_review = match &attempt {
        Some(a) if a.status != AttemptStatus::InProgress => journal.pending_review(&work, &a.id)?,
        _ => false,
    };
    let probe_url = work.settings.probe().filter(|_| active).map(str::to_string);
    Ok(Some(StudentWork {
        probe_url,
        id: work.id,
        title: work.title,
        active,
        deadline_at: work.deadline_at,
        my_status,
        results_available,
        results: work.settings.results,
        allow_download: work.settings.allow_download,
        pending_review,
        late_answers: attempt.as_ref().map_or(Ok(0), |a| journal.late_not_counted(&a.id))?,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// У работ урока могут быть разные сайты: о нынешней нельзя судить по сайту законченной.
    #[test]
    fn internet_check_is_judged_by_running_works() {
        use crate::works::{tests::sample_doc, WorkSettings};
        let (j, room) = (Journal::in_memory().unwrap(), Room::new(None));
        let now = crate::now_ms();
        let l = j.start_lesson(LessonMode::Open, None, None, now).unwrap();
        let req = JoinRequest { lesson_id: l.id.clone(), student_id: None, name: Some("Иванов".into()), code: Some(l.join_code.clone()) };
        let p = j.join_lesson(&req, now).unwrap().participant;
        let start = |url: &str| {
            let settings = WorkSettings { probe_url: Some(url.into()), ..Default::default() };
            let w = j.start_work(&l.id, &sample_doc(), None, &settings, None, now).unwrap();
            let a = j.open_attempt(&w, &p.id, now).unwrap();
            (w, a)
        };
        let confirmed = || lesson_view(&j, &room).unwrap().unwrap().internet.unwrap().confirmed;
        let (first, a) = start("https://a.test");
        j.conn()
            .execute("INSERT INTO phone_signals (attempt_id, signal_id, kind, at, ms) VALUES (?1, 's', 'internet', ?2, 0)", rusqlite::params![a.id, now as i64])
            .unwrap();
        assert!(confirmed());
        j.end_work(&first.id, now).unwrap();
        assert!(confirmed(), "идущих нет — по законченной");
        start("https://b.test");
        assert!(!confirmed());
    }
    use crate::lessons::JoinRequest;

    #[test]
    fn finished_lesson_leaves_nothing_in_memory() {
        let room = Room::new(None);
        room.heard("p");
        room.set_ready("p");
        room.broadcast(RoomEvent::WorkEnded);
        assert!(room.is_ready("p") && room.contacts().contains_key("p"));
        room.broadcast(RoomEvent::LessonEnded);
        assert!(!room.is_ready("p") && room.contacts().is_empty());
    }

    #[test]
    fn teacher_view_named_lesson_shows_whole_class_with_presence() {
        let j = Journal::in_memory().unwrap();
        let room = Room::new(None);
        let c = j.create_class("5А", 1).unwrap();
        let s = j
            .add_students(&c.id, &["Петрова Анна".into(), "Иванов Иван".into(), "Сидоров Олег".into()], 1)
            .unwrap()
            .added;
        let l = j.start_lesson(LessonMode::Named, Some(&c.id), None, 1).unwrap();
        let join = |sid: &str| {
            j.join_lesson(&JoinRequest { lesson_id: l.id.clone(), student_id: Some(sid.into()), name: None, code: Some(l.join_code.clone()) }, 2)
                .unwrap()
        };
        let ivanov = join(&s[1].id);
        let petrova = join(&s[0].id);
        room.connected(&ivanov.participant.id);
        room.connected(&petrova.participant.id);
        room.disconnected(&petrova.participant.id);

        let view = lesson_view(&j, &room).unwrap().unwrap();
        let got: Vec<_> = view.entries.iter().map(|e| (e.name.as_str(), e.presence)).collect();
        assert_eq!(
            got,
            [
                ("Иванов Иван", Presence::Online),
                ("Петрова Анна", Presence::Offline),
                ("Сидоров Олег", Presence::Absent)
            ]
        );
    }

    #[test]
    fn many_changes_reach_the_teacher_as_few_events() {
        let (tell, told) = mpsc::channel();
        let tell = Mutex::new(tell);
        let room = Room::with_teacher(Some(Box::new(move || tell.lock().unwrap().send(()).unwrap())));
        let wait = Duration::from_secs(10);
        room.notify_teacher();
        told.recv_timeout(wait).unwrap();
        for _ in 0..1_000 {
            room.notify_teacher();
        }
        // Последнее изменение дошло; ещё одно событие — если пауза кончилась посреди цикла.
        told.recv_timeout(wait).unwrap();
        let mut more = 0;
        while told.recv_timeout(TELL_EVERY * 2).is_ok() {
            more += 1;
        }
        assert!(more <= 1, "лишних событий: {more}");
        room.notify_teacher();
        told.recv_timeout(wait).unwrap();
    }

    #[test]
    fn presence_counts_multiple_tabs() {
        let room = Room::new(None);
        room.connected("p");
        room.connected("p");
        room.disconnected("p");
        assert!(room.is_online("p"));
        room.disconnected("p");
        assert!(!room.is_online("p"));
    }

    #[test]
    fn polling_counts_as_online() {
        let room = Room::new(None);
        assert!(!room.is_online("p"));
        room.polled("p");
        assert!(room.is_online("p"));
    }

    #[test]
    fn student_state_flow() {
        let j = Journal::in_memory().unwrap();
        assert!(student_state(&j, None, None, 0).unwrap().lesson.is_none());

        let c = j.create_class("5А", 1).unwrap();
        let s = j.add_students(&c.id, &["Иванов Иван".into(), "Петрова Анна".into()], 1).unwrap().added;
        let l = j.start_lesson(LessonMode::Named, Some(&c.id), None, 1).unwrap();

        let before = student_state(&j, None, Some(&l.join_code), 0).unwrap();
        assert_eq!(before.lesson.unwrap().class_name.as_deref(), Some("5А"));
        assert!(before.roster.unwrap().iter().all(|r| !r.taken));

        let joined = j
            .join_lesson(&JoinRequest { lesson_id: l.id.clone(), student_id: Some(s[0].id.clone()), name: None, code: Some(l.join_code.clone()) }, 2)
            .unwrap();

        // Другой телефон видит имя занятым.
        let other = student_state(&j, Some("чужой-токен"), Some(&l.join_code), 0).unwrap();
        let roster = other.roster.unwrap();
        assert!(roster.iter().find(|r| r.student_id == s[0].id).unwrap().taken);
        assert!(other.me.is_none());

        // Без кода (или со старым) новый телефон списка не видит — нужен свежий QR.
        let no_code = student_state(&j, None, Some("WRONG"), 0).unwrap();
        assert!(no_code.need_code && no_code.roster.is_none());

        // Сам ученик — подписан, список ему уже не нужен.
        let mine = student_state(&j, Some(&joined.token), None, 0).unwrap();
        assert_eq!(mine.me.unwrap().name, "Иванов Иван");
        assert!(mine.roster.is_none());
    }

    #[test]
    fn work_qr_admits_only_its_students() {
        use crate::works::{tests::sample_doc, WorkSettings};
        let j = Journal::in_memory().unwrap();
        let c = j.create_class("8А", 1).unwrap();
        let s = j
            .add_students(&c.id, &["Аов А".into(), "Бов Б".into(), "Вов В".into(), "Гов Г".into()], 1)
            .unwrap()
            .added;
        let l = j.start_lesson(LessonMode::Named, Some(&c.id), None, 1).unwrap();
        let set = WorkSettings::default();
        let start = |list: Option<&[String]>, t| j.start_work(&l.id, &sample_doc(), None, &set, list, t).unwrap();
        let w1 = start(Some(&[s[0].id.clone(), s[1].id.clone()]), 10);
        let w2 = start(None, 11);
        assert_ne!(w1.join_code, w2.join_code);
        let names = |code: &str| -> Vec<String> {
            student_state(&j, None, Some(code), 0).unwrap().roster.unwrap().into_iter().map(|r| r.name).collect()
        };
        assert_eq!(names(&w1.join_code), ["Аов А", "Бов Б"]);
        assert_eq!(names(&w2.join_code), ["Вов В", "Гов Г"]);
        assert_eq!(names(&l.join_code).len(), 4);

        let join = |sid: &str, code: &str| {
            j.join_lesson(&JoinRequest { lesson_id: l.id.clone(), student_id: Some(sid.into()), name: None, code: Some(code.into()) }, 20)
        };
        assert!(join(&s[2].id, &w1.join_code).is_err());
        let a = join(&s[0].id, &w1.join_code.to_lowercase()).unwrap().participant;
        assert_eq!(j.work_for(&a).unwrap().unwrap().0.id, w1.id);

        // Работа «по QR»: кто подключился по её коду, тот её и пишет.
        let w3 = start(Some(&[]), 30);
        let g = join(&s[3].id, &w3.join_code).unwrap().participant;
        assert_eq!(j.work_for(&g).unwrap().unwrap().0.id, w3.id);
        assert_eq!(names(&w2.join_code), ["Вов В"]);

        // «Новый QR» работы: старый код больше не пускает.
        let fresh = j.new_work_code(&w1.id).unwrap();
        assert!(student_state(&j, None, Some(&w1.join_code), 0).unwrap().need_code);
        assert_eq!(names(&fresh), ["Аов А", "Бов Б"]);
        // После завершения работы её QR не пускает.
        j.end_work(&w2.id, 40).unwrap();
        assert!(student_state(&j, None, Some(&w2.join_code), 0).unwrap().need_code);
    }

    #[test]
    fn room_event_json_shape() {
        let json = serde_json::to_string(&RoomEvent::Kicked { participant_id: "p1".into() }).unwrap();
        assert_eq!(json, r#"{"type":"kicked","participantId":"p1"}"#);
        assert_eq!(serde_json::to_string(&RoomEvent::LessonStarted).unwrap(), r#"{"type":"lesson_started"}"#);
        let json = serde_json::to_string(&RoomEvent::WakeUp { participant_id: "p2".into() }).unwrap();
        assert_eq!(json, r#"{"type":"wake_up","participantId":"p2"}"#);
    }
}
