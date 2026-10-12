//! Отладочный сервер урока без окна Tauri — для разработки сайта ученика в браузере.
//!
//!   cargo run --features devserver --bin devserver
//!
//! Журнал в памяти, класс «5А» из пяти учеников. Действия учителя — служебными адресами:
//!   /dev/start?mode=named|open   начать урок
//!   /dev/end                      завершить урок
//!   /dev/kick?name=Иванов         сбросить ученика
//!   /dev/view                     что видит учитель

use crate::journal::Journal;
use crate::lessons::LessonMode;
use crate::room::{lesson_view, Room, RoomEvent};
use crate::server::{router, ServerCtx};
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
                "/dev/start",
                get({
                    let (j, r) = (j.clone(), r.clone());
                    move |Query(q): Query<HashMap<String, String>>| async move {
                        let mode = if q.get("mode").map(String::as_str) == Some("open") {
                            LessonMode::Open
                        } else {
                            LessonMode::Named
                        };
                        let res = j.start_lesson(mode, Some(&class_id), now_ms());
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
                                let _ = j.remove_participant(&p.id);
                                r.broadcast(RoomEvent::Kicked { participant_id: p.id });
                                format!("сброшен {}", p.name)
                            }
                            None => "не найден".into(),
                        }
                    }
                }),
            )
            .route(
                "/dev/view",
                get(move || async move { Json(serde_json::to_value(lesson_view(&j, &r).ok().flatten()).unwrap_or_default()) }),
            );

        let app = dev.merge(router(ServerCtx { app: None, journal, room }));
        let listener = tokio::net::TcpListener::bind("0.0.0.0:8765").await.expect("порт 8765 занят");
        println!("Отладочный сервер: http://localhost:8765  (команды: /dev/start, /dev/end, /dev/kick?name=, /dev/view)");
        axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>())
            .await
            .expect("serve");
    });
}
