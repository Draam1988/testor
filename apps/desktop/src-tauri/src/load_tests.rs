//! Имитатор класса: 35 телефонов настоящими запросами и WebSocket, рядом — окно учителя.
//! Не проверка, а замер, поэтому запускается вручную (команда — docs/ai/checks.md).

use crate::journal::Journal;
use crate::lessons::LessonMode;
use crate::now_ms;
use crate::room::{lesson_view, Room, RoomEvent};
use crate::server::{deadline_watcher, router, ServerCtx};
use crate::works::{tests::sample_doc, WorkSettings};
use futures_util::StreamExt;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

const PHONES: usize = 35;
const QUESTIONS: usize = 20;
/// Класс подписывается за столько секунд.
const JOIN_MS: u64 = 15_000;
/// Между ответами одного ученика — вдесятеро чаще, чем в жизни.
const ANSWER_MS: (u64, u64) = (1_000, 3_000);

type Socket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;
type Timings = Arc<Mutex<BTreeMap<String, Vec<f64>>>>;

/// Повторяемая случайность: замеры до и после должны быть об одном и том же.
struct Dice(u64);
impl Dice {
    fn between(&mut self, (from, to): (u64, u64)) -> Duration {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        Duration::from_millis(from + (self.0 >> 33) % (to - from))
    }
}

struct Phone {
    http: reqwest::Client,
    base: String,
    code: String,
    token: Option<String>,
    ws: Socket,
    timings: Timings,
    dice: Dice,
    state: Value,
}

impl Phone {
    async fn socket(base: &str, token: Option<&str>) -> Socket {
        let query = token.map(|t| format!("?token={t}")).unwrap_or_default();
        tokio_tungstenite::connect_async(format!("ws://{base}/ws{query}")).await.unwrap().0
    }

    async fn call(&self, path: &str, body: Option<Value>) -> Value {
        let url = format!("http://{}{path}", self.base);
        let mut request = match &body {
            Some(body) => self.http.post(url).json(body),
            None => self.http.get(url),
        };
        if let Some(token) = &self.token {
            request = request.header("x-testor-token", token);
        } else {
            request = request.header("x-testor-code", &self.code);
        }
        let started = Instant::now();
        let response = request.send().await.unwrap();
        let status = response.status();
        let answer = response.json().await.unwrap_or(Value::Null);
        assert!(status.is_success(), "{path}: {status} {answer}");
        self.timings.lock().unwrap().entry(path.into()).or_default().push(started.elapsed().as_secs_f64() * 1000.0);
        answer
    }

    async fn refresh(&mut self) {
        self.state = self.call("/api/state", None).await;
    }

    /// Ждёт, отвечая на события, как страница: одно перечитывание на пачку, через 150–450 мс.
    async fn wait(&mut self, time: Duration, until: impl Fn(&Value) -> bool) {
        let end = Instant::now() + time;
        let mut refresh_at: Option<Instant> = None;
        while !until(&self.state) && Instant::now() < end {
            let wake = refresh_at.unwrap_or(end).min(end);
            match tokio::time::timeout_at(wake.into(), self.ws.next()).await {
                Ok(Some(Ok(message))) if message.is_text() => {
                    refresh_at.get_or_insert(Instant::now() + self.dice.between((150, 450)));
                }
                Ok(Some(Ok(_))) => {}
                Ok(_) => panic!("соединение оборвалось"),
                Err(_) if refresh_at.is_some_and(|t| t <= Instant::now()) => {
                    refresh_at = None;
                    self.refresh().await;
                }
                Err(_) => {}
            }
        }
    }

    async fn lesson(mut self, student: String, lesson: String) {
        self.refresh().await;
        self.refresh().await; // страница читает состояние при загрузке и при открытии соединения
        let before = self.dice.between((500, JOIN_MS));
        self.wait(before, |_| false).await;
        let joined = self.call("/api/join", Some(json!({ "lessonId": lesson, "studentId": student, "code": self.code }))).await;
        self.token = joined["token"].as_str().map(String::from);
        self.ws = Self::socket(&self.base, self.token.as_deref()).await;
        self.refresh().await;
        self.refresh().await;
        self.call("/api/ready", Some(json!({}))).await;

        self.wait(Duration::from_secs(60), |s| s["work"]["active"] == true).await;
        assert!(self.state["work"]["active"] == true, "телефон не узнал о начале работы");
        let work = self.call("/api/work/open", Some(json!({}))).await;
        for (i, question) in work["questions"].as_array().unwrap().iter().enumerate() {
            let pause = self.dice.between(ANSWER_MS);
            self.wait(pause, |_| false).await;
            let answer = json!({ "workId": work["workId"], "questionId": question["id"], "answer": [question["options"][0]["id"]] });
            self.call("/api/work/answer", Some(answer)).await;
            if i % 5 == 4 {
                let left = json!([{ "id": crate::journal::new_id(), "at": now_ms() - 2_000, "hidden": true }, { "id": crate::journal::new_id(), "at": now_ms(), "hidden": false }]);
                self.call("/api/work/activity", Some(json!({ "workId": work["workId"], "events": left }))).await;
            }
        }
        self.call("/api/work/submit", Some(json!({ "workId": work["workId"] }))).await;
        self.refresh().await;
        self.wait(Duration::from_secs(60), |s| s["work"]["active"] == false).await;
        assert!(self.state["work"]["active"] == false, "телефон не узнал о конце работы");
        self.call("/api/work/result", None).await;
    }
}

fn line(name: &str, list: &mut [f64]) {
    list.sort_by(f64::total_cmp);
    let at = |share: f64| list.get(((list.len() as f64 * share) as usize).min(list.len().saturating_sub(1))).copied().unwrap_or(0.0);
    println!("{name:<24} {:>6}   {:>8.1} {:>8.1} {:>8.1}   {:>9.0}", list.len(), at(0.5), at(0.95), at(1.0), list.iter().sum::<f64>());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "замер, минута: cargo test --release --locked load_tests -- --ignored --nocapture"]
async fn class_of_35_phones() {
    let dir = tempfile::tempdir().unwrap();
    let journal = Arc::new(Journal::open(&dir.path().join("journal.db")).unwrap());
    let names: Vec<String> = (1..=PHONES).map(|i| format!("Ученик {i:02}")).collect();
    let class = journal.create_class("5А", now_ms()).unwrap();
    let students = journal.add_students(&class.id, &names, now_ms()).unwrap().added;

    // Окно учителя: на каждое событие перечитывает пульт, запросы идут по очереди.
    let (tell, events) = mpsc::channel::<Instant>();
    let tell = Mutex::new(tell);
    let room = Room::with_teacher(Some(Box::new(move || {
        let _ = tell.lock().unwrap().send(Instant::now());
    })));
    let teacher = std::thread::spawn({
        let (journal, room) = (journal.clone(), Arc::downgrade(&room));
        move || {
            let (mut views, mut late) = (Vec::new(), Vec::new());
            while let Ok(at) = events.recv() {
                let Some(room) = room.upgrade() else { break };
                let started = Instant::now();
                lesson_view(&journal, &room).unwrap();
                views.push(started.elapsed().as_secs_f64() * 1000.0);
                journal.active_lesson().unwrap(); // шапка окна
                late.push(at.elapsed().as_secs_f64() * 1000.0);
            }
            (views, late)
        }
    });

    let ctx = ServerCtx { app: None, journal: journal.clone(), room: room.clone() };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("127.0.0.1:{}", listener.local_addr().unwrap().port());
    let server = tokio::spawn(async move { axum::serve(crate::sockets::phones(listener), router(ctx).into_make_service_with_connect_info::<SocketAddr>()).await });
    let watchers = [tokio::spawn(deadline_watcher(journal.clone(), room.clone())), tokio::spawn(crate::connection::watcher(journal.clone(), room.clone()))];

    let lesson = journal.start_lesson(LessonMode::Named, Some(&class.id), None, now_ms()).unwrap();
    let timings = Timings::default();
    let mut phones = Vec::new();
    for (i, student) in students.iter().enumerate() {
        let phone = Phone {
            http: reqwest::Client::new(),
            base: base.clone(),
            code: lesson.join_code.clone(),
            token: None,
            ws: Phone::socket(&base, None).await,
            timings: timings.clone(),
            dice: Dice(i as u64 + 1),
            state: Value::Null,
        };
        phones.push(tokio::spawn(phone.lesson(student.id.clone(), lesson.id.clone())));
    }
    tokio::time::sleep(Duration::from_millis(JOIN_MS + 2_000)).await;

    let mut doc = sample_doc();
    let one = doc.questions[0].clone();
    doc.questions = (0..QUESTIONS).map(|i| crate::test_file::Question { id: format!("q{i}"), ..one.clone() }).collect();
    let settings = WorkSettings { results: crate::works::ResultsPolicy::Immediate, ..Default::default() };
    let work = journal.start_work(&lesson.id, &doc, None, &settings, None, now_ms()).unwrap();
    room.broadcast(RoomEvent::WorkStarted);
    while journal.work_progress(&work).unwrap().iter().filter(|p| p.score.is_some()).count() < PHONES {
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert!(phones.iter().all(|p| !p.is_finished()), "телефон остановился раньше времени");
    }
    journal.end_work(&work.id, now_ms()).unwrap();
    room.broadcast(RoomEvent::WorkEnded);
    for phone in phones {
        phone.await.unwrap();
    }
    for task in watchers {
        task.abort();
    }
    server.abort();
    drop(room);
    // Сервер отпускает комнату не сразу.
    tokio::time::sleep(Duration::from_millis(500)).await;

    println!("\n{:<24} {:>6}   {:>8} {:>8} {:>8}   {:>9}", "мс", "число", "половина", "95 %", "худший", "всего");
    for (path, list) in timings.lock().unwrap().iter_mut() {
        line(path, list);
    }
    let (mut views, mut late) = teacher.join().unwrap();
    line("пульт: чтение", &mut views);
    line("пульт: от события", &mut late);
}
