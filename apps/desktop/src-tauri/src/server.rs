//! Локальный веб-сервер для телефонов учеников: отдаёт вшитый сайт и API.

use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        ConnectInfo, Query, State,
    },
    http::{header, HeaderMap, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use futures_util::{SinkExt, StreamExt};
use rust_embed::RustEmbed;
use serde::Serialize;
use serde::Deserialize;
use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::sync::broadcast::error::RecvError;

use crate::error::AppError;
use crate::journal::Journal;
use crate::lessons::JoinRequest;
use crate::now_ms;
use crate::room::{self, Room, RoomEvent};

/// Заголовок с токеном телефона (выдаётся при подписи в уроке).
const TOKEN_HEADER: &str = "x-testor-token";
/// Как часто проверять, что телефон на связи.
const PING_EVERY: Duration = Duration::from_secs(10);
/// Нет ответа дольше — считаем, что связь пропала (заблокирован экран и т.п.).
const DEAD_AFTER: Duration = Duration::from_secs(25);

/// Общее состояние для обработчиков сервера.
#[derive(Clone)]
pub struct ServerCtx {
    /// Нет в тестах сервера (без окна Tauri).
    pub app: Option<AppHandle>,
    pub journal: Arc<Journal>,
    pub room: Arc<Room>,
}

/// Предпочтительный порт; если занят — следующие по порядку, затем любой свободный.
const PREFERRED_PORT: u16 = 8765;
const PORT_ATTEMPTS: u16 = 20;

#[derive(RustEmbed)]
#[folder = "../../student/dist/"]
struct StudentSite;

pub fn bind() -> std::io::Result<TcpListener> {
    let listener = (PREFERRED_PORT..PREFERRED_PORT + PORT_ATTEMPTS)
        .find_map(|port| TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)).ok())
        .map_or_else(|| TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)), Ok)?;
    listener.set_nonblocking(true)?;
    Ok(listener)
}

pub fn router(ctx: ServerCtx) -> Router {
    Router::new()
        .route("/api/ping", get(ping))
        .route("/api/state", get(state))
        .route("/api/join", post(join))
        .route("/api/leave", post(leave))
        .route("/ws", get(ws))
        .fallback(static_file)
        .with_state(ctx)
}

pub fn spawn(listener: TcpListener, ctx: ServerCtx) {
    tauri::async_runtime::spawn(async move {
        let router = router(ctx);
        let listener = tokio::net::TcpListener::from_std(listener).expect("listener");
        if let Err(e) = axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        {
            eprintln!("сервер для учеников остановился: {e}");
        }
    });
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PingResponse {
    app: &'static str,
    version: &'static str,
    server_time: u64,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct DeviceConnected {
    ip: String,
    user_agent: String,
    at: u64,
}

async fn ping(
    State(ServerCtx { app, .. }): State<ServerCtx>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Json<PingResponse> {
    let user_agent = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let _ = app.as_ref().map(|app| app.emit(
        "device-connected",
        DeviceConnected {
            ip: addr.ip().to_string(),
            user_agent,
            at: now_ms(),
        },
    ));
    Json(PingResponse {
        app: "testor",
        version: env!("CARGO_PKG_VERSION"),
        server_time: now_ms(),
    })
}

// ── Урок: подпись ученика и состояние ──────────────────────────────────────

/// Ошибка API: текст показывается ученику.
struct ApiError(StatusCode, String);

impl From<AppError> for ApiError {
    fn from(e: AppError) -> Self {
        Self(StatusCode::CONFLICT, e.0)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(serde_json::json!({ "error": self.1 }))).into_response()
    }
}

type ApiResult<T> = Result<Json<T>, ApiError>;

fn token(headers: &HeaderMap) -> Option<&str> {
    headers.get(TOKEN_HEADER).and_then(|v| v.to_str().ok()).filter(|t| !t.is_empty())
}

async fn state(State(ctx): State<ServerCtx>, headers: HeaderMap) -> ApiResult<room::StudentState> {
    let state = room::student_state(&ctx.journal, token(&headers))?;
    if let Some(me) = &state.me {
        ctx.room.polled(&me.participant_id);
    }
    Ok(Json(state))
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct JoinResponse {
    token: String,
    participant_id: String,
}

async fn join(State(ctx): State<ServerCtx>, Json(req): Json<JoinRequest>) -> ApiResult<JoinResponse> {
    let joined = ctx.journal.join_lesson(&req, now_ms())?;
    // Остальные телефоны на экране выбора должны увидеть, что имя занято.
    ctx.room.broadcast(RoomEvent::Refresh);
    Ok(Json(JoinResponse { token: joined.token, participant_id: joined.participant.id }))
}

/// «Это не я»: ученик сам отказывается от выбранного имени.
async fn leave(State(ctx): State<ServerCtx>, headers: HeaderMap) -> ApiResult<()> {
    if let Some(p) = token(&headers).and_then(|t| ctx.journal.participant_by_token(t).ok().flatten()) {
        ctx.journal.remove_participant(&p.id)?;
        ctx.room.broadcast(RoomEvent::Refresh);
    }
    Ok(Json(()))
}

#[derive(Deserialize)]
struct WsQuery {
    token: Option<String>,
}

/// Постоянное соединение с телефоном: по нему приходят события урока,
/// а сам факт соединения означает «ученик на связи».
async fn ws(ws: WebSocketUpgrade, Query(q): Query<WsQuery>, State(ctx): State<ServerCtx>) -> Response {
    ws.on_upgrade(move |socket| handle_socket(socket, ctx, q.token))
}

async fn handle_socket(socket: WebSocket, ctx: ServerCtx, token: Option<String>) {
    let participant = token
        .as_deref()
        .and_then(|t| ctx.journal.participant_by_token(t).ok().flatten());
    if let Some(p) = &participant {
        ctx.room.connected(&p.id);
    }

    let mut events = ctx.room.subscribe();
    let (mut sink, mut stream) = socket.split();
    let mut ping = tokio::time::interval(PING_EVERY);
    let mut last_seen = Instant::now();

    loop {
        tokio::select! {
            event = events.recv() => match event {
                Ok(event) => {
                    let text = serde_json::to_string(&event).unwrap_or_default();
                    if sink.send(Message::Text(text.into())).await.is_err() {
                        break;
                    }
                }
                // Пропустили часть событий — телефон всё равно перечитает состояние.
                Err(RecvError::Lagged(_)) => {
                    let text = serde_json::to_string(&RoomEvent::Refresh).unwrap_or_default();
                    if sink.send(Message::Text(text.into())).await.is_err() {
                        break;
                    }
                }
                Err(RecvError::Closed) => break,
            },
            msg = stream.next() => match msg {
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                Some(Ok(_)) => last_seen = Instant::now(),
            },
            _ = ping.tick() => {
                if last_seen.elapsed() > DEAD_AFTER || sink.send(Message::Ping(Default::default())).await.is_err() {
                    break;
                }
            }
        }
    }

    if let Some(p) = &participant {
        ctx.room.disconnected(&p.id);
    }
}

/// Файлы сайта ученика. Неизвестные пути отдают index.html (одностраничное приложение).
async fn static_file(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    if path.starts_with("api/") {
        return StatusCode::NOT_FOUND.into_response();
    }
    let (path, file) = match StudentSite::get(path) {
        Some(f) if !path.is_empty() => (path, f),
        _ => match StudentSite::get("index.html") {
            Some(f) => ("index.html", f),
            None => return (StatusCode::NOT_FOUND, "сайт ученика не собран").into_response(),
        },
    };

    let mime = mime_guess::from_path(path).first_or_octet_stream();
    // Файлы в assets/ имеют хеш в имени — их можно кешировать навсегда.
    let cache = if path.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    (
        [
            (header::CONTENT_TYPE, mime.as_ref().to_string()),
            (header::CACHE_CONTROL, cache.to_string()),
        ],
        file.data,
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    //! Сервер целиком, как его видит телефон: настоящие HTTP-запросы и WebSocket.
    use super::*;
    use crate::lessons::LessonMode;
    use crate::room::{lesson_view, Presence};
    use tokio_tungstenite::tungstenite;

    struct TestServer {
        base: String,
        journal: Arc<Journal>,
        room: Arc<Room>,
        http: reqwest::Client,
    }

    async fn start() -> TestServer {
        let journal = Arc::new(Journal::in_memory().unwrap());
        let room = Room::new(None);
        let ctx = ServerCtx { app: None, journal: journal.clone(), room: room.clone() };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, router(ctx).into_make_service_with_connect_info::<SocketAddr>())
                .await
                .unwrap();
        });
        TestServer { base: format!("127.0.0.1:{}", addr.port()), journal, room, http: reqwest::Client::new() }
    }

    impl TestServer {
        async fn state(&self, token: Option<&str>) -> serde_json::Value {
            let mut req = self.http.get(format!("http://{}/api/state", self.base));
            if let Some(t) = token {
                req = req.header(TOKEN_HEADER, t);
            }
            req.send().await.unwrap().json().await.unwrap()
        }

        async fn join(&self, body: serde_json::Value) -> (u16, serde_json::Value) {
            let res = self.http.post(format!("http://{}/api/join", self.base)).json(&body).send().await.unwrap();
            (res.status().as_u16(), res.json().await.unwrap())
        }

        async fn ws(
            &self,
            token: Option<&str>,
        ) -> tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>> {
            let q = token.map(|t| format!("?token={t}")).unwrap_or_default();
            tokio_tungstenite::connect_async(format!("ws://{}/ws{q}", self.base)).await.unwrap().0
        }

        fn presence(&self) -> Vec<(String, Presence)> {
            lesson_view(&self.journal, &self.room)
                .unwrap()
                .unwrap()
                .entries
                .into_iter()
                .map(|e| (e.name, e.presence))
                .collect()
        }
    }

    /// Ждём, пока условие станет верным (сервер обрабатывает соединения асинхронно).
    async fn eventually(mut f: impl FnMut() -> bool) {
        for _ in 0..100 {
            if f() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("условие не выполнилось");
    }

    async fn next_event(
        ws: &mut tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
    ) -> serde_json::Value {
        loop {
            let msg = tokio::time::timeout(Duration::from_secs(2), ws.next()).await.unwrap().unwrap().unwrap();
            if let tungstenite::Message::Text(t) = msg {
                return serde_json::from_str(&t).unwrap();
            }
        }
    }

    #[tokio::test]
    async fn named_lesson_full_flow() {
        let s = start().await;

        // Урока нет — телефон ждёт.
        assert!(s.state(None).await["lesson"].is_null());
        let mut anon = s.ws(None).await;

        // Учитель начинает урок — анонимный телефон получает событие.
        let c = s.journal.create_class("5А", 1).unwrap();
        let students = s
            .journal
            .add_students(&c.id, &["Иванов Иван".into(), "Петрова Анна".into()], 1)
            .unwrap()
            .added;
        let lesson = s.journal.start_lesson(LessonMode::Named, Some(&c.id), 1).unwrap();
        s.room.broadcast(RoomEvent::LessonStarted);
        assert_eq!(next_event(&mut anon).await["type"], "lesson_started");

        // Телефон видит список класса.
        let st = s.state(None).await;
        assert_eq!(st["lesson"]["className"], "5А");
        assert_eq!(st["roster"].as_array().unwrap().len(), 2);

        // Подписывается Ивановым — остальные телефоны получают сигнал перечитать список.
        let ivanov = &students[0];
        let (code, body) = s.join(serde_json::json!({ "lessonId": lesson.id, "studentId": ivanov.id })).await;
        assert_eq!(code, 200);
        assert_eq!(next_event(&mut anon).await["type"], "refresh");
        let token = body["token"].as_str().unwrap().to_string();
        assert_eq!(s.state(Some(&token)).await["me"]["name"], "Иванов Иван");

        // Второй телефон не может взять то же имя — понятная ошибка.
        let (code, body) = s.join(serde_json::json!({ "lessonId": lesson.id, "studentId": ivanov.id })).await;
        assert_eq!(code, 409);
        assert!(body["error"].as_str().unwrap().contains("уже выбрано"));

        // Телефон только что запросил состояние — уже «на связи» (запасной путь без WebSocket).
        assert_eq!(s.presence()[0], ("Иванов Иван".into(), Presence::Online));
        let mut phone = s.ws(Some(&token)).await;
        eventually(|| s.presence()[0].1 == Presence::Online).await;
        assert_eq!(s.presence()[1], ("Петрова Анна".into(), Presence::Absent));

        // Учитель сбрасывает Иванова — телефон получает событие, токен перестаёт действовать.
        let pid = body_participant(&s, &token);
        s.journal.remove_participant(&pid).unwrap();
        s.room.broadcast(RoomEvent::Kicked { participant_id: pid.clone() });
        let ev = next_event(&mut phone).await;
        assert_eq!(ev["type"], "kicked");
        assert_eq!(ev["participantId"], pid.as_str());
        assert!(s.state(Some(&token)).await["me"].is_null());

        phone.close(None).await.unwrap();
        drop(phone);

        // Урок завершён.
        s.journal.end_lesson(&lesson.id, 2).unwrap();
        s.room.broadcast(RoomEvent::LessonEnded);
        // Анонимный телефон получал и предыдущие события (kicked рассылается всем) — ищем нужное.
        while next_event(&mut anon).await["type"] != "lesson_ended" {}
        assert!(s.state(Some(&token)).await["lesson"].is_null());
    }

    fn body_participant(s: &TestServer, token: &str) -> String {
        s.journal.participant_by_token(token).unwrap().unwrap().id
    }

    #[tokio::test]
    async fn presence_drops_when_phone_disconnects() {
        let s = start().await;
        let lesson = s.journal.start_lesson(LessonMode::Open, None, 1).unwrap();
        let (_, body) = s.join(serde_json::json!({ "lessonId": lesson.id, "name": "Сидоров Олег" })).await;
        let token = body["token"].as_str().unwrap().to_string();

        let ws = s.ws(Some(&token)).await;
        eventually(|| s.presence() == [("Сидоров Олег".to_string(), Presence::Online)]).await;
        drop(ws);
        eventually(|| s.presence() == [("Сидоров Олег".to_string(), Presence::Offline)]).await;
    }

    #[tokio::test]
    async fn leave_frees_the_name() {
        let s = start().await;
        let lesson = s.journal.start_lesson(LessonMode::Open, None, 1).unwrap();
        let (_, body) = s.join(serde_json::json!({ "lessonId": lesson.id, "name": "Сидоров Олег" })).await;
        let token = body["token"].as_str().unwrap();
        let res = s
            .http
            .post(format!("http://{}/api/leave", s.base))
            .header(TOKEN_HEADER, token)
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), 200);
        assert!(s.state(Some(token)).await["me"].is_null());
        let (code, _) = s.join(serde_json::json!({ "lessonId": lesson.id, "name": "Сидоров Олег" })).await;
        assert_eq!(code, 200);
    }

    #[tokio::test]
    async fn open_join_errors_are_readable() {
        let s = start().await;
        let lesson = s.journal.start_lesson(LessonMode::Open, None, 1).unwrap();
        let (code, body) = s.join(serde_json::json!({ "lessonId": lesson.id, "name": " " })).await;
        assert_eq!(code, 409);
        assert_eq!(body["error"], "Введите фамилию и имя");
    }
}
