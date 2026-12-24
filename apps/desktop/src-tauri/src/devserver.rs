//! Отладочный сервер урока без окна Tauri — для разработки сайта ученика в браузере.
//!
//!   cargo run --features devserver --bin devserver
//!
//! Журнал в памяти, класс «5А» из пяти учеников. Действия учителя — служебными адресами:
//!   /dev/start?mode=named|open   начать урок (без кода в адресе; &code=1 — с кодом)
//!   /dev/end                      завершить урок
//!   /dev/kick?name=Иванов         сбросить ученика (&over=1 — «начать заново»)
//!   /dev/wake?name=Иванов         «Проснись!» — на телефоне «НЕ СПИ!» на пару секунд
//!   /dev/view                     что видит учитель
//!   /dev/newcode                  «Новый QR» — новый код урока
//!   /dev/work?timer=2&shuffle=1   запустить демо-тест (таймер в минутах, перемешивание)
//!   /dev/work_end                 завершить работу
//!   /dev/extend?min=1             добавить время
//!   (у /dev/work ещё results=immediate|manual|never, show=1 — показывать правильные,
//!    lock=1 — запрет перевыбора, nodl=1 — без сохранения разбора картинкой,
//!    probe=https://… — проверка интернета)
//!   /dev/release                  открыть результаты
//!   /dev/phone                    страница для телефона: все сигналы ухода и связи
//!   /dev/signals                  что прислали телефоны, таблицей (?clear=1 — стереть)

use crate::journal::Journal;
use crate::lessons::LessonMode;
use crate::room::{lesson_view, Room, RoomEvent};
use crate::test_file::{AnswerOption, Question, TestDoc};
use crate::works::{ResultsPolicy, WorkSettings};
use crate::server::{deadline_watcher, router, ServerCtx};
use crate::now_ms;
use axum::{extract::Query, routing::get, Json, Router};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;

pub fn run() {
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    rt.block_on(async {
        let journal = Arc::new(Journal::in_memory().expect("journal"));
        let class = journal.create_class("5А", now_ms()).expect("class");
        let names = ["Иванов Иван", "Петрова Анна", "Сидоров Олег", "Ёлкина Мария", "Абрамов Пётр"];
        journal
            .add_students(&class.id, &names.map(String::from), now_ms())
            .expect("students");
        let room = Room::new(None);

        let (j, r, class_id) = (journal.clone(), room.clone(), class.id.clone());
        let dev = Router::new()
            .route(
                "/dev/room",
                get({
                    let j = j.clone();
                    move |Query(q): Query<HashMap<String, String>>| async move {
                        let label = q.get("label").cloned().unwrap_or_else(|| "Кабинет".into());
                        let code = q.get("code").map(String::as_str);
                        match j.room_code_create(&label, code, now_ms()) {
                            Ok(rc) => format!("{} {}", rc.id, rc.code),
                            Err(e) => format!("Err({e:?})"),
                        }
                    }
                }),
            )
            .route(
                "/dev/start",
                get({
                    let (j, r) = (j.clone(), r.clone());
                    move |Query(q): Query<HashMap<String, String>>| async move {
                        let mode = if q.get("mode").map(String::as_str) == Some("open") {
                            LessonMode::Open
                        } else {
                            LessonMode::Named
                        };
                        // ?room=1 — начать урок с первым кодом кабинета (напечатанный QR).
                        let room_code_id = if q.contains_key("room") {
                            j.room_codes().ok().and_then(|list| list.first().map(|rc| rc.id.clone()))
                        } else {
                            None
                        };
                        let res = j.start_lesson(mode, Some(&class_id), room_code_id.as_deref(), now_ms());
                        // Для скриптов проверки — урок без кода; ?code=1 — с кодом, как в программе.
                        if let Ok(l) = &res {
                            if !q.contains_key("code") && room_code_id.is_none() {
                                let _ = j.set_join_code(&l.id, "");
                            }
                        }
                        r.broadcast(RoomEvent::LessonStarted);
                        format!("{res:?}")
                    }
                }),
            )
            .route(
                "/dev/end",
                get({
                    let (j, r) = (j.clone(), r.clone());
                    move || async move {
                        if let Ok(Some(l)) = j.active_lesson() {
                            let _ = j.end_lesson(&l.id, now_ms());
                        }
                        r.broadcast(RoomEvent::LessonEnded);
                        "ok"
                    }
                }),
            )
            .route(
                "/dev/kick",
                get({
                    let (j, r) = (j.clone(), r.clone());
                    move |Query(q): Query<HashMap<String, String>>| async move {
                        let name = q.get("name").cloned().unwrap_or_default();
                        let Ok(Some(l)) = j.active_lesson() else { return "нет урока".to_string() };
                        let found = j.participants(&l.id).unwrap_or_default().into_iter().find(|p| p.name.contains(&name));
                        match found {
                            Some(p) => {
                                let _ = match q.get("over").and(j.work_for(&p).ok().flatten()) {
                                    Some((w, _)) => j.remove_and_discard(&p.id, &w.id),
                                    None => j.remove_participant(&p.id),
                                };
                                r.broadcast(RoomEvent::Kicked { participant_id: p.id });
                                format!("сброшен {}", p.name)
                            }
                            None => "не найден".into(),
                        }
                    }
                }),
            )
            .route(
                "/dev/wake",
                get({
                    let (j, r) = (j.clone(), r.clone());
                    move |Query(q): Query<HashMap<String, String>>| async move {
                        let name = q.get("name").cloned().unwrap_or_default();
                        let Ok(Some(l)) = j.active_lesson() else { return "нет урока".to_string() };
                        let found = j.participants(&l.id).unwrap_or_default().into_iter().find(|p| p.name.contains(&name));
                        match found {
                            Some(p) => {
                                // Как кнопка учителя: предупреждение записывается в счётчик, затем телефон получает «ВНИМАНИЕ».
                                if j.warn_participant(&p.id).is_err() {
                                    return "ученик уже отключился".to_string();
                                }
                                r.broadcast(RoomEvent::WakeUp { participant_id: p.id });
                                format!("разбужен {}", p.name)
                            }
                            None => "не найден".into(),
                        }
                    }
                }),
            )
            .route(
                "/dev/work",
                get({
                    let (j, r) = (j.clone(), r.clone());
                    move |Query(q): Query<HashMap<String, String>>| async move {
                        let Ok(Some(l)) = j.active_lesson() else { return "нет урока".to_string() };
                        let settings = WorkSettings {
                            timer_minutes: q.get("timer").and_then(|t| t.parse().ok()),
                            shuffle_questions: q.contains_key("shuffle"),
                            shuffle_options: q.contains_key("shuffle"),
                            results: match q.get("results").map(String::as_str) {
                                Some("manual") => ResultsPolicy::Manual,
                                Some("never") => ResultsPolicy::Never,
                                _ => ResultsPolicy::Immediate,
                            },
                            show_correct: q.contains_key("show"),
                            review_after_end: q.contains_key("later"),
                            lock_answers: q.contains_key("lock"),
                            watermark: q.contains_key("mark"),
                            allow_download: !q.contains_key("nodl"),
                            probe_url: q.get("probe").cloned(),
                            ..Default::default()
                        };
                        // for=Иванов,Петрова — выдать только им (по началу имени).
                        let assignees: Option<Vec<String>> = q.get("for").map(|names| {
                            let ps = j.participants(&l.id).unwrap_or_default();
                            names
                                .split(',')
                                .filter_map(|n| ps.iter().find(|p| p.name.starts_with(n.trim())).map(|p| p.id.clone()))
                                .collect()
                        });
                        let mut doc = demo_test();
                        if let Some(t) = q.get("title") {
                            doc.title = t.clone();
                        }
                        let res = j.start_work(&l.id, &doc, None, &settings, assignees.as_deref(), now_ms());
                        r.broadcast(RoomEvent::WorkStarted);
                        format!("{:?}", res.map(|w| (w.id, w.join_code)))
                    }
                }),
            )
            .route(
                "/dev/work_end",
                get({
                    let (j, r) = (j.clone(), r.clone());
                    move || async move {
                        for w in j.active_works().unwrap_or_default() {
                            let _ = j.end_work(&w.id, now_ms());
                        }
                        r.broadcast(RoomEvent::WorkEnded);
                        "ok"
                    }
                }),
            )
            .route(
                "/dev/extend",
                get({
                    let (j, r) = (j.clone(), r.clone());
                    move |Query(q): Query<HashMap<String, String>>| async move {
                        let min = q.get("min").and_then(|m| m.parse().ok()).unwrap_or(1);
                        let res: Vec<_> = j.active_works().unwrap_or_default().iter().map(|w| j.extend_work(&w.id, min, crate::now_ms())).collect();
                        r.broadcast(RoomEvent::TimeChanged);
                        format!("{:?}", res.into_iter().map(|r| r.map(|w| w.deadline_at)).collect::<Vec<_>>())
                    }
                }),
            )
            .route(
                "/dev/release",
                get({
                    let (j, r) = (j.clone(), r.clone());
                    move || async move {
                        let l = j.active_lesson().ok().flatten();
                        for w in l.and_then(|l| j.current_batch(&l.id).ok()).unwrap_or_default() {
                            let _ = j.release_results(&w.id, now_ms());
                        }
                        r.broadcast(RoomEvent::ResultsReleased);
                        "ok"
                    }
                }),
            )
            .route(
                "/dev/newcode",
                get({
                    let j = j.clone();
                    move || async move {
                        match j.active_lesson() {
                            Ok(Some(l)) => {
                                let code = crate::lessons::new_join_code();
                                let _ = j.set_join_code(&l.id, &code);
                                code
                            }
                            _ => "нет урока".into(),
                        }
                    }
                }),
            )
            .route(
                "/dev/view",
                get(move || async move { Json(serde_json::to_value(lesson_view(&j, &r).ok().flatten()).unwrap_or_default()) }),
            )
            .merge(signals_routes());

        tokio::spawn(deadline_watcher(journal.clone(), room.clone()));
        tokio::spawn(crate::connection::watcher(journal.clone(), room.clone()));
        let app = dev.merge(router(ServerCtx { app: None, journal, room }));
        let listener = tokio::net::TcpListener::bind("0.0.0.0:8765").await.expect("порт 8765 занят");
        println!("Отладочный сервер: http://localhost:8765  (команды: /dev/start, /dev/end, /dev/kick?name=, /dev/view)");
        axum::serve(crate::sockets::phones(listener), app.into_make_service_with_connect_info::<SocketAddr>())
            .await
            .expect("serve");
    });
}

/// Проверка на настоящих телефонах, какие сигналы они дают (docs/ai/integrity.md, матрица).
fn signals_routes() -> Router {
    type Signals = Arc<std::sync::Mutex<Vec<serde_json::Value>>>;
    let saved = Signals::default();
    let received = saved.clone();
    Router::new()
        .route("/dev/phone", get(|| async { axum::response::Html(include_str!("devsignals.html")) }))
        .route("/dev/awake.mp4", get(|| async { ([("content-type", "video/mp4")], include_bytes!("devawake.mp4").as_slice()) }))
        .route(
            "/dev/signals",
            get(move |Query(q): Query<HashMap<String, String>>| async move {
                let mut list = saved.lock().unwrap_or_else(|e| e.into_inner());
                if q.contains_key("clear") {
                    list.clear();
                }
                signals_table(&list)
            })
            .post(move |Json(events): Json<Vec<serde_json::Value>>| async move {
                let mut list = received.lock().unwrap_or_else(|e| e.into_inner());
                for e in events {
                    // Ответ мог потеряться: повтор не записывается дважды.
                    if list.len() < 50_000 && !list.iter().any(|old| old["id"] == e["id"]) {
                        list.push(e);
                    }
                }
            }),
        )
}

/// Таблица с табуляцией — вставляется в электронную таблицу. «Задержка» — от события до удачной отправки.
fn signals_table(list: &[serde_json::Value]) -> String {
    let mut out = String::from("телефон\tдействие\tзагрузка\tвремя\tсчётчик\tзадержка\tсобытие\tвидимость\tфокус\tonLine\tсеть\tразмер\tподробности\n");
    for e in list {
        let cell = |key: &str| match &e[key] {
            serde_json::Value::String(s) => s.replace(['\t', '\n', '\r'], " "),
            serde_json::Value::Null => String::new(),
            other => other.to_string(),
        };
        // Обе отметки — по часам телефона: со сбитыми часами задержка остаётся верной.
        let delay = e["sent"].as_i64().unwrap_or_default() - e["at"].as_i64().unwrap_or_default();
        let row = ["phone", "step", "load", "at", "mono"].map(cell).join("\t");
        let rest = ["kind", "visible", "focus", "online", "net", "size", "more"].map(cell).join("\t");
        out.push_str(&format!("{row}\t{delay}\t{rest}\n"));
    }
    out
}

/// Демо-тест: оба типа вопросов и картинка.
fn demo_test() -> TestDoc {
    let opt = |id: &str, text: &str, correct: bool| AnswerOption {
        id: id.into(),
        text: text.into(),
        image_id: None,
        correct,
    };
    let q = |id: &str, kind: &str, text: &str, points: f64, options: Vec<AnswerOption>| Question {
        id: id.into(),
        kind: kind.into(),
        text: text.into(),
        image_id: None,
        points,
        data: serde_json::json!({}),
        options,
    };
    // Полоска из 4 частей, 2 закрашены синим (PNG 361×80).
    let png = "iVBORw0KGgoAAAANSUhEUgAAAWkAAABQCAIAAABUGxPIAAAB7UlEQVR42u3UMQ0AIAxFwTrCAJ5QjgYgISzdujHcCxj4SS+6JNWL89uY3n3WSGssvayR1mAHO9jBDnawgx3sYAc72MEOdrCDHexgBzvYwQ5rsIMd7GAHO9jBDnawgx3sYAc72MEOdrCDHexgh9jBDnawgx3sYAc72MEOdrCDHexgBzvYwQ52sEPsYAc72MEOdrCDHexgBzvYwQ52sIMd7GAHO9ghdrCDHexgBzvYwQ52sIMd7GAHO9jBDnawgx3sEDvYwQ52sIMd7GAHO9jBDnawgx3sYAc72MEO12IEdrCDHexgBzvYwQ52sIMd7GAHO9jBDnawgx2uxRrsYAc72MEOdrCDHexgBzvYwQ52sIMd7GAHO8QOdrCDHexgBzvYwQ52sIMd7GAHO9jBDnawgx1iBzvYwQ52sIMd7GAHO9jBDnawgx3sYAc72MEOsYMd7GAHO9jBDnawgx3sYAc72MEOdrCDHexgh9jBDnawgx3sYAc72MEOdrCDHexgBzvYwQ52WMORsIMd7GAHO9jBDnawgx3sYAc72MEOdrCDHeywhmthBzvYwQ52sIMd7GAHO9jBDnawgx3sYAc72OGxgx3sYAc72MEOdrCDHexgBzvYwQ52sIMd7GCHxw52sIMd7GAHO9jBDnb8Y4ckVdvHGtxJXrVLwgAAAABJRU5ErkJggg==";
    let mut assets = std::collections::BTreeMap::new();
    assets.insert("pie".to_string(), crate::test_file::Asset { mime: "image/png".into(), data: png.into() });
    let mut with_image = q(
        "q3",
        "single",
        "Какая часть полоски закрашена синим?",
        1.0,
        vec![opt("g", "1/2", true), opt("h", "1/3", false), opt("i", "2/3", false)],
    );
    with_image.image_id = Some("pie".into());
    let mut short = q("q5", "short", "Запишите 1/4 + 1/4 десятичной дробью", 1.0, vec![]);
    short.data = serde_json::json!({ "answers": ["0,5"], "numeric": true });
    let true_false = q("q6", "truefalse", "1/2 больше 1/3", 1.0, vec![opt("t", "Верно", true), opt("f", "Неверно", false)]);
    let mut matching = q("q7", "matching", "Сопоставьте страны и столицы", 1.0, vec![]);
    matching.data = serde_json::json!({
        "pairs": [
            { "id": "p1", "left": "Франция", "right": "Париж" },
            { "id": "p2", "left": "Италия", "right": "Рим" },
            { "id": "p3", "left": "Испания", "right": "Мадрид" }
        ],
        "extras": [{ "id": "x1", "text": "Лондон" }]
    });
    let mut ordering = q("q8", "ordering", "Расставьте дроби по возрастанию", 1.0, vec![]);
    ordering.data = serde_json::json!({ "items": [
        { "id": "i1", "text": "$\\frac{1}{4}$" }, { "id": "i2", "text": "$\\frac{1}{3}$" }, { "id": "i3", "text": "$\\frac{1}{2}$" }
    ] });
    let mut cloze = q("q9", "cloze", "Вставьте пропущенные слова", 1.0, vec![]);
    cloze.data = serde_json::json!({
        "passage": "Столица Франции — {{g1}}, а 2+2={{g2}}.",
        "gaps": [
            { "id": "g1", "kind": "input", "answers": ["Париж", "Paris"], "options": [], "correct": null },
            { "id": "g2", "kind": "select", "answers": [],
              "options": [{ "id": "o1", "text": "4" }, { "id": "o2", "text": "5" }, { "id": "o3", "text": "22" }], "correct": "o1" }
        ]
    });
    let mut essay = q("q10", "essay", "Объясните, как сложить дроби с разными знаменателями", 3.0, vec![]);
    essay.data = serde_json::json!({ "maxLength": 1000 });
    TestDoc {
        title: "Дроби — демо".into(),
        subject: "Математика".into(),
        author: String::new(),
        grade_level: String::new(),
        difficulty: String::new(),
        created_at: 0,
        updated_at: 0,
        settings: serde_json::json!({}),
        questions: vec![
            q("q1", "single", "Чему равно $\\frac{1}{2}+\\frac{1}{4}$?", 1.0, vec![opt("a", "$\\frac{3}{4}$", true), opt("b", "2/6", false), opt("c", "1/6", false)]),
            q(
                "q2",
                "multiple",
                "Какие дроби равны 1/2?",
                2.0,
                vec![opt("d", "2/4", true), opt("e", "3/5", false), opt("f", "5/10", true), opt("k", "4/6", false)],
            ),
            with_image,
            q("q4", "single", "Какая дробь больше?", 1.0, vec![opt("l", "3/4", true), opt("m", "2/3", false)]),
            short,
            true_false,
            matching,
            ordering,
            cloze,
            essay,
        ],
        variants: vec![],
        assets,
    }
}
