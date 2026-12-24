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
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Write as _;
use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::sync::broadcast::error::RecvError;

use crate::answer::Answer;
use crate::error::{AppError, ErrorKind};
use crate::journal::Journal;
use crate::lessons::{JoinRequest, LessonMode, Participant};
use crate::works::{AttemptStatus, Work};
use crate::now_ms;
use crate::room::{self, Room, RoomEvent};

/// Заголовок с токеном телефона (выдаётся при подписи в уроке).
const TOKEN_HEADER: &str = "x-testor-token";
/// Заголовок с кодом урока из адреса страницы.
const CODE_HEADER: &str = "x-testor-code";
/// Как часто проверять, что телефон на связи (браузер отвечает на ping сам).
const PING_EVERY: Duration = Duration::from_secs(3);
/// Нет ответа дольше — считаем, что связь пропала (выключен Wi‑Fi, заблокирован экран).
/// Три пропущенных ping: учитель видит «нет связи» примерно через 10 секунд.
const DEAD_AFTER: Duration = Duration::from_secs(9);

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
        .route("/api/ready", post(ready))
        .route("/api/wake-shown", post(wake_shown))
        .route("/api/work/open", post(work_open))
        .route("/api/work/answer", post(work_answer))
        .route("/api/work/submit", post(work_submit))
        .route("/api/work/late", post(work_late))
        .route("/api/work/activity", post(work_activity))
        .route("/api/work/result", get(work_result))
        .route("/api/work/{work_id}/asset/{asset_id}", get(work_asset))
        .route("/ws", get(ws))
        .fallback(static_file)
        .layer(axum::middleware::map_response(protect))
        .with_state(ctx)
}

/// Защитные заголовки всех ответов. Содержимое тестов приходит от чужих людей.
async fn protect(mut response: Response) -> Response {
    let headers = response.headers_mut();
    let mut set = |name, value| {
        headers.entry(name).or_insert(axum::http::HeaderValue::from_static(value));
    };
    set(header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    set(header::REFERRER_POLICY, "no-referrer");
    set(header::CONTENT_SECURITY_POLICY, "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; connect-src * ws:; object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'");
    response
}

/// Таймер работы: время выходит на стороне программы, а не телефона.
/// Раз в секунду закрывает работу, у которой истёк срок.
pub async fn deadline_watcher(journal: Arc<Journal>, room: Arc<Room>) {
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    loop {
        tick.tick().await;
        if journal.close_expired_works(now_ms()).is_ok_and(|closed| !closed.is_empty()) {
            room.broadcast(RoomEvent::WorkEnded);
        }
    }
}

pub fn spawn(listener: TcpListener, ctx: ServerCtx) {
    tauri::async_runtime::spawn(deadline_watcher(ctx.journal.clone(), ctx.room.clone()));
    tauri::async_runtime::spawn(crate::connection::watcher(ctx.journal.clone(), ctx.room.clone()));
    tauri::async_runtime::spawn(async move {
        let router = router(ctx);
        let listener = tokio::net::TcpListener::from_std(listener).expect("listener");
        if let Err(e) = axum::serve(
            crate::sockets::phones(listener),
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
        .chars()
        .take(300)
        .collect();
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

/// Ошибка API: текст показывается ученику, код (если есть) — для решений страницы.
struct ApiError(StatusCode, String, Option<&'static str>);

/// Приём закончился: телефон перечитывает состояние. По тексту ошибки страница ничего не решает.
const CODE_CLOSED: &str = "closed";

impl ApiError {
    fn new(status: StatusCode, text: String) -> Self {
        Self(status, text, None)
    }

    fn closed(text: &str) -> Self {
        Self(StatusCode::CONFLICT, text.into(), Some(CODE_CLOSED))
    }
}

impl From<AppError> for ApiError {
    fn from(e: AppError) -> Self {
        match e.1 {
            ErrorKind::Refusal => Self::new(StatusCode::CONFLICT, e.0),
            ErrorKind::Closed => Self::closed(&e.0),
            // Сбой программы, а не отказ: 5xx велит телефону повторить, подробности ученику не нужны.
            _ => {
                eprintln!("сбой при обработке запроса: {e}");
                Self::new(StatusCode::INTERNAL_SERVER_ERROR, "Сбой на компьютере учителя — попробуйте ещё раз".into())
            }
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let mut body = serde_json::json!({ "error": self.1 });
        if let Some(code) = self.2 {
            body["code"] = code.into();
        }
        (self.0, Json(body)).into_response()
    }
}

type ApiResult<T> = Result<Json<T>, ApiError>;

fn token(headers: &HeaderMap) -> Option<&str> {
    headers.get(TOKEN_HEADER).and_then(|v| v.to_str().ok()).filter(|t| !t.is_empty())
}

async fn state(State(ctx): State<ServerCtx>, headers: HeaderMap) -> ApiResult<room::StudentState> {
    let code = headers.get(CODE_HEADER).and_then(|v| v.to_str().ok());
    // Подписанный ученик открыл страницу по QR работы — работа выдаётся и ему.
    if let (Some(token), Some(code)) = (token(&headers), code) {
        if ctx.journal.enter_work_by_code(token, code)? {
            ctx.room.notify_teacher();
        }
    }
    let state = room::student_state(&ctx.journal, token(&headers), code, now_ms())?;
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
    // Остальные телефоны на экране выбора должны увидеть, что имя занято (только именной режим:
    // в открытом чужая подпись ничего не меняет, а класс входит по одному — без лишней волны
    // перечитываний на всю комнату). Окно учителя обновляется в обоих режимах.
    if let Ok(Some(lesson)) = ctx.journal.active_lesson() {
        if lesson.mode == LessonMode::Named {
            ctx.room.broadcast(RoomEvent::NameTaken);
        } else {
            ctx.room.notify_teacher();
        }
    }
    Ok(Json(JoinResponse { token: joined.token, participant_id: joined.participant.id }))
}

/// Ученик подготовил телефон и ждёт работы.
async fn ready(State(ctx): State<ServerCtx>, headers: HeaderMap) -> ApiResult<()> {
    let participant = signed(&ctx, &headers)?;
    ctx.room.set_ready(&participant.id);
    Ok(Json(()))
}

/// «Проснись!» показано на экране, а не просто отправлено. Без номера сообщают страницы, открытые до обновления.
async fn wake_shown(State(ctx): State<ServerCtx>, headers: HeaderMap, body: axum::body::Bytes) -> ApiResult<()> {
    #[derive(serde::Deserialize)]
    struct Shown {
        number: u32,
    }
    let participant = signed(&ctx, &headers)?;
    let changed = match serde_json::from_slice::<Shown>(&body) {
        Ok(shown) => ctx.journal.warnings_seen(&participant.id, shown.number)?,
        Err(_) => ctx.journal.warning_shown(&participant.id)?,
    };
    if changed {
        ctx.room.notify_teacher();
    }
    Ok(Json(()))
}

/// «Это не я»: ученик сам отказывается от выбранного имени.
async fn leave(State(ctx): State<ServerCtx>, headers: HeaderMap) -> ApiResult<()> {
    // Сбой журнала — не «отписан»: телефон, забыв подпись, оставил бы имя занятым.
    if let Some(p) = token(&headers).map(|t| ctx.journal.participant_by_token(t)).transpose()?.flatten() {
        ctx.journal.leave_lesson(&p.id)?;
        ctx.room.broadcast(RoomEvent::Refresh);
    }
    Ok(Json(()))
}

// ── Работа: вопросы, ответы, сдача ────────────────────────────────────────

/// Участник по токену; телефон на связи.
fn signed(ctx: &ServerCtx, headers: &HeaderMap) -> Result<Participant, ApiError> {
    let participant = token(headers)
        .map(|t| ctx.journal.participant_by_token(t))
        .transpose()?
        .flatten()
        .ok_or_else(|| ApiError::new(StatusCode::UNAUTHORIZED, "Вы не подписаны в уроке".into()))?;
    ctx.room.heard(&participant.id);
    Ok(participant)
}

/// Участник по токену и его идущая работа — для запросов во время работы.
fn current_work(ctx: &ServerCtx, headers: &HeaderMap) -> Result<(Participant, Work), ApiError> {
    let participant = signed(ctx, headers)?;
    let work = match ctx.journal.work_for(&participant)? {
        Some((w, true)) => w,
        _ => return Err(ApiError::closed("Работа уже завершена")),
    };
    Ok((participant, work))
}

/// Вопрос для телефона — без отметок правильных ответов.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PublicQuestion {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    text: String,
    image_id: Option<String>,
    points: f64,
    /// Данные типа без правильных ответов: краткий ответ — { numeric }.
    data: serde_json::Value,
    options: Vec<PublicOption>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PublicOption {
    id: String,
    text: String,
    image_id: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WorkPayload {
    work_id: String,
    title: String,
    /// Запрет перевыбора: телефон показывает кнопку «Ответить» и закрепляет ответ.
    lock_answers: bool,
    watermark: bool,
    deadline_at: Option<u64>,
    server_now: u64,
    questions: Vec<PublicQuestion>,
    answers: HashMap<String, Answer>,
}

/// Ученик открывает работу: создаётся (или продолжается) его попытка.
async fn work_open(State(ctx): State<ServerCtx>, headers: HeaderMap) -> ApiResult<WorkPayload> {
    let (participant, work) = current_work(&ctx, &headers)?;
    let attempt = ctx.journal.open_attempt(&work, &participant.id, now_ms())?;
    if attempt.status != AttemptStatus::InProgress {
        return Err(ApiError::closed("Работа уже сдана"));
    }
    ctx.room.notify_teacher();

    let doc = ctx.journal.work_doc(&work.id)?;
    let mut questions: Vec<PublicQuestion> = attempt
        .question_order
        .iter()
        .filter_map(|qid| doc.questions.iter().find(|q| &q.id == qid))
        .map(|q| {
            let order = attempt.option_order.get(&q.id);
            let options = match order {
                Some(ids) => ids.iter().filter_map(|id| q.options.iter().find(|o| &o.id == id)).collect(),
                None => q.options.iter().collect::<Vec<_>>(),
            };
            PublicQuestion {
                id: q.id.clone(),
                kind: q.kind.clone(),
                text: q.text.clone(),
                image_id: q.image_id.clone(),
                points: q.points,
                data: crate::works::public_data(q, &attempt.option_order),
                options: options
                    .into_iter()
                    .map(|o| PublicOption { id: o.id.clone(), text: o.text.clone(), image_id: o.image_id.clone() })
                    .collect(),
            }
        })
        .collect();

    let mut answers = ctx.journal.answers(&attempt.id)?;
    for public in &mut questions {
        if public.kind == "matching" {
            let q = doc.questions.iter().find(|q| q.id == public.id).unwrap();
            let aliases = crate::matching_public::aliases(&ctx.journal, &attempt, q)?;
            crate::matching_public::encode_data(&mut public.data, &aliases);
            if let Some(answer) = answers.get_mut(&q.id) { crate::matching_public::encode_answer(answer, &aliases); }
        }
    }
    Ok(Json(WorkPayload {
        lock_answers: work.settings.lock_answers,
        watermark: work.settings.watermark,
        work_id: work.id,
        title: work.title,
        deadline_at: work.deadline_at,
        server_now: now_ms(),
        questions,
        answers,
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AnswerRequest {
    work_id: Option<String>,
    question_id: String,
    /// Ответ любого вида; `optionIds` — прежнее имя поля (страница, открытая до обновления).
    #[serde(alias = "optionIds")]
    answer: Answer,
}

async fn work_answer(
    State(ctx): State<ServerCtx>,
    headers: HeaderMap,
    Json(req): Json<AnswerRequest>,
) -> ApiResult<()> {
    let (participant, work) = current_work(&ctx, &headers)?;
    if req.work_id.as_ref().is_some_and(|id| id != &work.id) {
        return Err(ApiError::closed("Эта работа уже завершена"));
    }
    let attempt = ctx
        .journal
        .attempt(&work.id, &participant.id)?
        .ok_or_else(|| ApiError::new(StatusCode::CONFLICT, "Работа не открыта".into()))?;
    let doc = ctx.journal.work_doc(&work.id)?;
    let answer = if let Some(q) = doc.questions.iter().find(|q| q.id == req.question_id && q.kind == "matching") {
        let aliases = crate::matching_public::aliases(&ctx.journal, &attempt, q)?;
        crate::matching_public::decode_answer(&req.answer, &aliases)?
    } else { req.answer };
    ctx.journal.save_answer(&work, &attempt, &req.question_id, &answer, now_ms())?;
    ctx.room.notify_teacher();
    Ok(Json(()))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SubmitRequest { work_id: Option<String> }
async fn work_submit(State(ctx): State<ServerCtx>, headers: HeaderMap, Json(req): Json<SubmitRequest>) -> ApiResult<()> {
    let (participant, work) = current_work(&ctx, &headers)?;
    if req.work_id.as_ref().is_some_and(|id| id != &work.id) {
        return Err(ApiError::closed("Эта работа уже завершена"));
    }
    let attempt = ctx
        .journal
        .attempt(&work.id, &participant.id)?
        .ok_or_else(|| ApiError::new(StatusCode::CONFLICT, "Работа не открыта".into()))?;
    ctx.journal.submit_attempt(&work, &attempt, now_ms())?;
    ctx.room.notify_teacher();
    Ok(Json(()))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LateRequest {
    work_id: String,
    /// Разбираются по одному: один испорченный ответ не должен потерять остальные.
    answers: std::collections::HashMap<String, serde_json::Value>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LateResponse {
    /// Попытка ещё открыта: ответы остаются на телефоне и уйдут обычным путём.
    open: bool,
    /// Сколько поздних ответов не вошло в балл.
    not_counted: u32,
}

/// Ответы, которые телефон не успел отправить до конца работы. Работает и после урока.
async fn work_late(State(ctx): State<ServerCtx>, headers: HeaderMap, Json(req): Json<LateRequest>) -> ApiResult<LateResponse> {
    use crate::late_answers::LateOutcome;
    let unknown = || ApiError::new(StatusCode::UNAUTHORIZED, "Вы не подписаны в уроке".into());
    let token = token(&headers).ok_or_else(unknown)?;
    // Испорченный ответ не должен потерять остальные.
    let answers = req.answers.into_iter().filter_map(|(id, v)| Some((id, serde_json::from_value(v).ok()?))).collect();
    let outcome = ctx.journal.accept_late_answers(token, &req.work_id, answers, now_ms())?.ok_or_else(unknown)?;
    if outcome != LateOutcome::StillOpen {
        ctx.room.notify_teacher();
    }
    Ok(Json(match outcome {
        LateOutcome::StillOpen => LateResponse { open: true, not_counted: 0 },
        LateOutcome::Stored(n) => LateResponse { open: false, not_counted: n },
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ActivityRequest {
    work_id: String,
    events: Vec<crate::activity::PhoneEvent>,
    /// Косвенные признаки; прежние страницы их не шлют.
    #[serde(default)]
    signals: Vec<crate::signals::PhoneSignal>,
    #[serde(flatten)]
    page: crate::activity::PageClock,
}
async fn work_activity(State(ctx): State<ServerCtx>, headers: HeaderMap, Json(req): Json<ActivityRequest>) -> ApiResult<()> {
    // На 401 и 403 телефон события больше не хранит: принять их некуда.
    let token = token(&headers).unwrap_or_default();
    let participant = ctx
        .journal
        .participant_for_late_answers(token)?
        .ok_or_else(|| ApiError::new(StatusCode::UNAUTHORIZED, "Вы не подписаны в уроке".into()))?;
    ctx.room.heard(&participant.id);
    // Пакеты одного ученика — по очереди: иначе его скрипт занял бы все потоки сервера.
    let turn = ctx.room.turn(&participant.id);
    let _turn = turn.lock().await;
    ctx.journal
        .accept_activity_from(token, &req.work_id, &req.events, &req.page, now_ms())?
        .ok_or_else(|| ApiError::new(StatusCode::FORBIDDEN, "Вы не участвовали в этой работе".into()))?;
    if !req.signals.is_empty() {
        ctx.journal.accept_signals(token, &req.work_id, &req.signals, &req.page, now_ms())?;
    }
    ctx.room.notify_teacher();
    Ok(Json(()))
}

/// Результат ученика: балл, оценка, разбор по вопросам (если политика работы позволяет).
async fn work_result(State(ctx): State<ServerCtx>, headers: HeaderMap) -> ApiResult<crate::reports::AttemptReport> {
    use crate::works::ResultsPolicy;
    // Журнал держим до конца: иначе между проверкой подписи и разбором учитель мог бы раздать
    // тот же тест новому уроку, и ключ ушёл бы к идущей работе.
    let _conn = ctx.journal.conn();
    let participant = token(&headers)
        .map(|t| ctx.journal.participant_by_token(t))
        .transpose()?
        .flatten()
        .ok_or_else(|| ApiError::new(StatusCode::UNAUTHORIZED, "Вы не подписаны в уроке".into()))?;
    let (work, _) = ctx
        .journal
        .work_for(&participant)?
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "Работы нет".into()))?;
    let attempt = ctx
        .journal
        .attempt(&work.id, &participant.id)?
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "Вы не участвовали в этой работе".into()))?;
    if !crate::reports::results_available(&work, &attempt) {
        let msg = match work.settings.results {
            ResultsPolicy::Never => "Результаты покажет учитель",
            ResultsPolicy::Manual => "Результаты появятся, когда учитель их откроет",
            ResultsPolicy::Immediate => "Результаты появятся, когда работа закончится",
        };
        return Err(ApiError::new(StatusCode::FORBIDDEN, msg.into()));
    }
    if crate::reports::twin_running(&ctx.journal, &work)? {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Результаты появятся, когда закончится другая работа с такими же вопросами".into()));
    }
    // Оценка до проверки предварительная: телефон её не получает, и разбор открытым не считается.
    if ctx.journal.pending_review(&work, &attempt.id)? {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Развёрнутые ответы проверяет учитель".into()));
    }
    let review = work.settings.show_correct;
    let mut report = crate::reports::attempt_report(&ctx.journal, &work, &attempt, &participant.name, review)?;
    if review {
        ctx.journal.mark_report_seen(&attempt.id, now_ms())?;
    }
    let doc = ctx.journal.work_doc(&work.id)?;
    for item in &mut report.questions {
        if item.kind != "matching" { continue; }
        let q = doc.questions.iter().find(|q| q.id == item.id).unwrap();
        let aliases = crate::matching_public::aliases(&ctx.journal, &attempt, q)?;
        if let Some(parts) = &mut item.parts { crate::matching_public::encode_data(parts, &aliases); }
        if let Some(given) = &mut item.given { crate::matching_public::encode_answer(given, &aliases); }
        if let Some(key) = item.key.as_mut().and_then(|key| key.as_object_mut()) {
            for value in key.values_mut() {
                if let Some(alias) = value.as_str().and_then(|v| aliases.get(v)) { *value = serde_json::Value::String(alias.clone()); }
            }
        }
    }
    Ok(Json(report))
}

/// Картинки из копии теста. Неизменны — кэшируются телефоном навсегда.
async fn work_asset(
    State(ctx): State<ServerCtx>,
    axum::extract::Path((work_id, asset_id)): axum::extract::Path<(String, String)>,
) -> Response {
    use base64::{engine::general_purpose::STANDARD as B64, Engine};
    let asset = match ctx.journal.work_image(&work_id, &asset_id) {
        Ok(Some(asset)) => asset,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(e) => return ApiError::from(e).into_response(),
    };
    let Ok(bytes) = B64.decode(&asset.data) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    (
        [
            (header::CONTENT_TYPE, crate::foreign::served_mime(&asset.mime, &bytes)),
            (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
            // Открыли картинку по прямой ссылке — она остаётся картинкой, а не страницей этого сайта.
            (header::CONTENT_SECURITY_POLICY, "default-src 'none'; sandbox"),
        ],
        bytes,
    )
        .into_response()
}

#[derive(Deserialize)]
struct WsQuery {
    token: Option<String>,
}

/// Постоянное соединение с телефоном: по нему приходят события урока,
/// а сам факт соединения означает «ученик на связи».
async fn ws(ws: WebSocketUpgrade, Query(q): Query<WsQuery>, State(ctx): State<ServerCtx>) -> Response {
    // Телефон по WebSocket ничего не сообщает; без предела сообщение копилось бы в памяти до 64 МБ.
    ws.max_message_size(1024).max_frame_size(1024).on_upgrade(move |socket| handle_socket(socket, ctx, q.token))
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
                Ok(RoomEvent::NameTaken) if participant.is_some() => {}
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
                Some(Ok(_)) => {
                    last_seen = Instant::now();
                    if let Some(p) = &participant {
                        ctx.room.heard(&p.id);
                    }
                }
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
async fn static_file(uri: Uri, headers: HeaderMap) -> Response {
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

    // Класс приходит по Wi-Fi: 30–40 телефонов одновременно забирают сайт,
    // поэтому крупные текстовые файлы отдаём сжатыми (MathJax: 1,6 МБ → ~0,6 МБ).
    if let Some(gzipped) = gzip_accepted(&headers, path, mime.as_ref(), &file.data) {
        // Bytes::from_owner держит Arc<Vec<u8>> без копирования содержимого.
        let body = axum::body::Bytes::from_owner(gzipped);
        return (
            [
                (header::CONTENT_TYPE, mime.as_ref().to_string()),
                (header::CACHE_CONTROL, cache.to_string()),
                (header::CONTENT_ENCODING, "gzip".to_string()),
            ],
            body,
        )
            .into_response();
    }

    (
        [
            (header::CONTENT_TYPE, mime.as_ref().to_string()),
            (header::CACHE_CONTROL, cache.to_string()),
        ],
        file.data,
    )
        .into_response()
}

/// Сжатые копии сайта: файлы вшиты и неизменны, сжимаются по одному разу.
fn gzip_accepted(headers: &HeaderMap, path: &str, mime: &str, data: &[u8]) -> Option<Arc<[u8]>> {
    fn compressible(mime: &str) -> bool {
        mime.starts_with("text/") || matches!(mime, "application/javascript" | "image/svg+xml" | "application/json")
    }
    fn accepts_gzip(headers: &HeaderMap) -> bool {
        headers
            .get(header::ACCEPT_ENCODING)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| {
                v.split(',')
                    .any(|part| part.trim().split(';').next().unwrap_or("").trim().eq_ignore_ascii_case("gzip"))
            })
    }
    if !compressible(mime) || data.len() < 1024 || !accepts_gzip(headers) {
        return None;
    }
    static CACHE: std::sync::OnceLock<Mutex<HashMap<String, Arc<[u8]>>>> = std::sync::OnceLock::new();
    // Ключ только для функции сжатия: путь уже проверен выше, в карту попадают сжимаемые файлы.
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(cached) = guard.get(path) {
        return Some(cached.clone());
    }
    let mut encoder = flate2::write::GzEncoder::new(Vec::with_capacity(data.len() / 4), flate2::Compression::default());
    encoder.write_all(data).ok()?;
    let compressed: Arc<[u8]> = encoder.finish().ok()?.into();
    guard.insert(path.to_string(), compressed.clone());
    Some(compressed)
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

        async fn state_with_code(&self, code: &str) -> serde_json::Value {
            let req = self.http.get(format!("http://{}/api/state", self.base)).header(CODE_HEADER, code);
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
        let lesson = s.journal.start_lesson(LessonMode::Named, Some(&c.id), None, 1).unwrap();
        s.room.broadcast(RoomEvent::LessonStarted);
        assert_eq!(next_event(&mut anon).await["type"], "lesson_started");

        // Без кода из QR телефон списка не видит — просят отсканировать QR.
        let st = s.state(None).await;
        assert_eq!(st["needCode"], true);
        assert!(st["roster"].is_null());

        // С кодом из QR — видит список класса.
        let st = s.state_with_code(&lesson.join_code).await;
        assert_eq!(st["lesson"]["className"], "5А");
        assert_eq!(st["roster"].as_array().unwrap().len(), 2);

        // Подписывается Ивановым — остальные телефоны получают сигнал перечитать список.
        let ivanov = &students[0];
        let (code, body) = s.join(serde_json::json!({ "lessonId": lesson.id, "code": lesson.join_code, "studentId": ivanov.id })).await;
        assert_eq!(code, 200);
        assert_eq!(next_event(&mut anon).await["type"], "refresh");
        let token = body["token"].as_str().unwrap().to_string();
        assert_eq!(s.state(Some(&token)).await["me"]["name"], "Иванов Иван");

        // Второй телефон не может взять то же имя — понятная ошибка.
        let (code, body) = s.join(serde_json::json!({ "lessonId": lesson.id, "code": lesson.join_code, "studentId": ivanov.id })).await;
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
        let lesson = s.journal.start_lesson(LessonMode::Open, None, None, 1).unwrap();
        let (_, body) = s.join(serde_json::json!({ "lessonId": lesson.id, "code": lesson.join_code, "name": "Сидоров Олег" })).await;
        let token = body["token"].as_str().unwrap().to_string();

        let ws = s.ws(Some(&token)).await;
        eventually(|| s.presence() == [("Сидоров Олег".to_string(), Presence::Online)]).await;
        drop(ws);
        eventually(|| s.presence() == [("Сидоров Олег".to_string(), Presence::Offline)]).await;
    }

    #[tokio::test]
    async fn wake_up_reaches_the_phone_of_that_participant() {
        let s = start().await;
        let lesson = s.journal.start_lesson(LessonMode::Open, None, None, 1).unwrap();
        let (_, body) = s.join(serde_json::json!({ "lessonId": lesson.id, "code": lesson.join_code, "name": "Сидоров Олег" })).await;
        let token = body["token"].as_str().unwrap().to_string();
        let participant_id = body_participant(&s, &token);
        let mut ws = s.ws(Some(&token)).await;
        eventually(|| s.presence()[0].1 == Presence::Online).await;

        s.room.broadcast(crate::room::RoomEvent::WakeUp { participant_id: participant_id.clone() });
        let ev = next_event(&mut ws).await;
        assert_eq!(ev["type"], "wake_up");
        assert_eq!(ev["participantId"], participant_id);

        // Счётчик предупреждений: каждый звонок учителя — плюс один, виден на пульте.
        s.journal.warn_participant(&participant_id).unwrap();
        s.journal.warn_participant(&participant_id).unwrap();
        let view = serde_json::to_value(lesson_view(&s.journal, &s.room).unwrap()).unwrap();
        assert_eq!(view["entries"][0]["warnings"], 2);
    }

    #[tokio::test]
    async fn pupil_cannot_leave_after_opening_the_work() {
        let s = start().await;
        let lesson = s.journal.start_lesson(LessonMode::Open, None, None, 1).unwrap();
        let (_, body) = s.join(serde_json::json!({ "lessonId": lesson.id, "code": lesson.join_code, "name": "Сидоров Олег" })).await;
        let token = body["token"].as_str().unwrap();
        s.journal.start_work(&lesson.id, &crate::works::tests::sample_doc(), None, &Default::default(), None, 2).unwrap();
        assert_eq!(s.post("/api/work/open", token, serde_json::json!({})).await.0, 200);
        assert_eq!(s.post("/api/leave", token, serde_json::json!({})).await.0, 409);
        s.journal.end_lesson(&lesson.id, 3).unwrap();
        assert_eq!(s.post("/api/leave", token, serde_json::json!({})).await.0, 200, "урока уже нет — отказывать не в чем");
        assert!(s.journal.participant_for_late_answers(token).unwrap().is_some());
        let removed: bool = s.journal.conn().query_row("SELECT removed FROM participants", [], |r| r.get(0)).unwrap();
        assert!(!removed);
    }

    #[tokio::test]
    async fn shown_warnings_are_counted_apart_from_sent() {
        let s = start().await;
        let lesson = s.journal.start_lesson(LessonMode::Open, None, None, 1).unwrap();
        let (_, body) = s.join(serde_json::json!({ "lessonId": lesson.id, "code": lesson.join_code, "name": "Сидоров Олег" })).await;
        let token = body["token"].as_str().unwrap();
        let id = body_participant(&s, token);
        let counts = || {
            let p = s.journal.participant(&id).unwrap().unwrap();
            (p.warnings, p.warnings_shown)
        };
        s.post("/api/wake-shown", token, serde_json::json!({})).await;
        assert_eq!(counts(), (0, Some(0)), "показать неотправленное нельзя");
        s.journal.warn_participant(&id).unwrap();
        s.journal.warn_participant(&id).unwrap();
        assert_eq!(s.post("/api/wake-shown", token, serde_json::json!({})).await.0, 200);
        assert_eq!(counts(), (2, Some(1)));
    }

    /// 7.2: телефон был без связи — напоминание ждёт его в состоянии, пока он не подтвердит показ.
    #[tokio::test]
    async fn missed_wake_up_waits_for_the_phone() {
        let s = start().await;
        let lesson = s.journal.start_lesson(LessonMode::Open, None, None, 1).unwrap();
        let (_, body) = s.join(serde_json::json!({ "lessonId": lesson.id, "code": lesson.join_code, "name": "Сидоров Олег" })).await;
        let token = body["token"].as_str().unwrap();
        let id = body_participant(&s, token);
        let sent_at = |at: i64| s.journal.conn().execute("UPDATE participants SET warned_at = ?1", [at]).unwrap();
        let wake = || async { s.state(Some(token)).await["me"]["wake"].clone() };
        let shown = || s.journal.participant(&id).unwrap().unwrap().warnings_shown;
        let doc = crate::works::tests::sample_doc();
        let w = s.journal.start_work(&lesson.id, &doc, None, &Default::default(), None, 1_000).unwrap();
        let a = s.journal.open_attempt(&w, &id, 1_100).unwrap();
        assert!(wake().await.is_null());
        s.journal.warn_participant(&id).unwrap();
        s.journal.warn_participant(&id).unwrap();
        sent_at(1_200);
        assert_eq!(wake().await, 2);
        // Показано одним — подтверждены оба; повтор и опоздавшее подтверждение ничего не меняют.
        for (number, expected) in [(2, 2), (2, 2), (1, 2), (99, 2)] {
            assert_eq!(s.post("/api/wake-shown", token, serde_json::json!({ "number": number })).await.0, 200);
            assert_eq!(shown(), Some(expected));
        }
        assert!(wake().await.is_null());
        // Сдал или работа кончилась — прежнее напоминание не нужно, новое — нужно.
        s.journal.warn_participant(&id).unwrap();
        sent_at(1_300);
        assert_eq!(wake().await, 3);
        s.journal.submit_attempt(&w, &a, 1_400).unwrap();
        assert!(wake().await.is_null());
        sent_at(1_500);
        assert_eq!(wake().await, 3);
        s.journal.end_work(&w.id, 1_600).unwrap();
        assert!(wake().await.is_null());
        s.journal.start_work(&lesson.id, &doc, None, &Default::default(), None, 1_700).unwrap();
        assert!(wake().await.is_null(), "в новую работу не переходит");
        // Часы перевели назад, и работа началась «в будущем»: новое напоминание всё равно показывается.
        s.journal.conn().execute("UPDATE works SET started_at = ?1 WHERE ended_at IS NULL", [now_ms() as i64 + 300_000]).unwrap();
        s.journal.warn_participant(&id).unwrap();
        assert_eq!(wake().await, 4);
    }

    #[tokio::test]
    async fn teacher_sees_who_is_ready() {
        let s = start().await;
        let lesson = s.journal.start_lesson(LessonMode::Open, None, None, 1).unwrap();
        let join = |name: &str| serde_json::json!({ "lessonId": lesson.id, "code": lesson.join_code, "name": name });
        let (_, body) = s.join(join("Белова Дарья")).await;
        s.join(join("Сидоров Олег")).await;
        assert_eq!(s.post("/api/ready", "чужой", serde_json::json!({})).await.0, 401);
        assert_eq!(s.post("/api/ready", body["token"].as_str().unwrap(), serde_json::json!({})).await.0, 200);
        let view = lesson_view(&s.journal, &s.room).unwrap().unwrap();
        let ready: Vec<_> = view.entries.iter().map(|e| (e.name.as_str(), e.ready)).collect();
        assert_eq!(ready, [("Белова Дарья", true), ("Сидоров Олег", false)]);
    }

    #[tokio::test]
    async fn leave_frees_the_name() {
        let s = start().await;
        let lesson = s.journal.start_lesson(LessonMode::Open, None, None, 1).unwrap();
        let (_, body) = s.join(serde_json::json!({ "lessonId": lesson.id, "code": lesson.join_code, "name": "Сидоров Олег" })).await;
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
        let (code, _) = s.join(serde_json::json!({ "lessonId": lesson.id, "code": lesson.join_code, "name": "Сидоров Олег" })).await;
        assert_eq!(code, 200);
    }

    impl TestServer {
        async fn post(&self, path: &str, token: &str, body: serde_json::Value) -> (u16, serde_json::Value) {
            let res = self
                .http
                .post(format!("http://{}{path}", self.base))
                .header(TOKEN_HEADER, token)
                .json(&body)
                .send()
                .await
                .unwrap();
            let code = res.status().as_u16();
            (code, res.json().await.unwrap_or(serde_json::Value::Null))
        }
    }

    /// Список имён обновляется у тех, кто ещё выбирает; подписанных чужая подпись не тревожит.
    #[tokio::test]
    async fn another_pupil_signing_in_wakes_only_the_unsigned() {
        let s = start().await;
        let class = s.journal.create_class("5А", 1).unwrap();
        let students = s.journal.add_students(&class.id, &["Петрова Анна".into(), "Сидоров Олег".into()], 1).unwrap().added;
        let lesson = s.journal.start_lesson(LessonMode::Named, Some(&class.id), None, 1).unwrap();
        let join = |i: usize| s.join(serde_json::json!({ "lessonId": lesson.id, "code": lesson.join_code, "studentId": students[i].id }));
        let (_, body) = join(0).await;
        let mut choosing = s.ws(None).await;
        let mut signed = s.ws(body["token"].as_str()).await;
        eventually(|| s.presence().iter().any(|(_, p)| *p == Presence::Online)).await;
        assert_eq!(join(1).await.0, 200);
        assert_eq!(next_event(&mut choosing).await["type"], "refresh");
        s.room.broadcast(RoomEvent::LessonEnded);
        assert_eq!(next_event(&mut signed).await["type"], "lesson_ended");
    }

    #[tokio::test]
    async fn long_message_breaks_the_socket() {
        let s = start().await;
        let mut ws = s.ws(None).await;
        let _ = ws.send(tungstenite::Message::Text("я".repeat(2000).into())).await;
        let end = async { while let Some(Ok(_)) = ws.next().await {} };
        tokio::time::timeout(Duration::from_secs(2), end).await.unwrap();
    }

    /// В журнале уже может лежать картинка из чужого теста, записанная как страница.
    #[tokio::test]
    async fn page_stored_as_a_picture_is_not_served_as_a_page() {
        use crate::works::{tests::sample_doc, WorkSettings};
        use base64::{engine::general_purpose::STANDARD as B64, Engine};
        let s = start().await;
        let lesson = s.journal.start_lesson(LessonMode::Open, None, None, 1).unwrap();
        let mut doc = sample_doc();
        let page = crate::test_file::Asset { mime: "text/html".into(), data: B64.encode("<script>alert(1)</script>") };
        doc.assets.insert("img".into(), page);
        doc.questions[0].image_id = Some("img".into());
        let work = s.journal.start_work(&lesson.id, &doc, None, &WorkSettings::default(), None, now_ms()).unwrap();
        let get = |path: String| s.http.get(format!("http://{}{path}", s.base)).send();

        let img = get(format!("/api/work/{}/asset/img", work.id)).await.unwrap();
        assert_eq!(img.headers()["content-type"], "application/octet-stream");
        assert_eq!(img.headers()["x-content-type-options"], "nosniff");
        assert!(img.headers()["content-security-policy"].to_str().unwrap().contains("sandbox"));
        for path in ["/", "/api/state"] {
            let res = get(path.into()).await.unwrap();
            assert_eq!(res.headers()["x-content-type-options"], "nosniff");
            assert!(res.headers()["content-security-policy"].to_str().unwrap().contains("script-src 'self'"));
        }
    }

    #[tokio::test]
    async fn work_flow_hides_correct_answers_and_grades_on_server() {
        use crate::works::{tests::sample_doc, WorkSettings};
        let s = start().await;
        let lesson = s.journal.start_lesson(LessonMode::Open, None, None, 1).unwrap();
        let (_, body) = s.join(serde_json::json!({ "lessonId": lesson.id, "code": lesson.join_code, "name": "Сидоров Олег" })).await;
        let token = body["token"].as_str().unwrap().to_string();

        // Работы ещё нет.
        assert!(s.state(Some(&token)).await["work"].is_null());
        let (code, _) = s.post("/api/work/open", &token, serde_json::json!({})).await;
        assert_eq!(code, 409);

        let mut doc = sample_doc();
        doc.assets.insert(
            "img".into(),
            crate::test_file::Asset { mime: "image/png".into(), data: "iVBORw0KGgo=".into() },
        );
        doc.questions[0].image_id = Some("img".into());
        let work = s
            .journal
            .start_work(&lesson.id, &doc, None, &WorkSettings { timer_minutes: Some(10), ..Default::default() }, None, now_ms())
            .unwrap();

        let st = s.state(Some(&token)).await;
        assert_eq!(st["work"]["active"], true);
        assert!(st["work"]["myStatus"].is_null());

        // Открыть работу: вопросы есть, правильных ответов нет нигде в ответе сервера.
        let (code, payload) = s.post("/api/work/open", &token, serde_json::json!({})).await;
        assert_eq!(code, 200);
        assert_eq!(payload["questions"].as_array().unwrap().len(), 2);
        assert!(payload["deadlineAt"].as_u64().is_some());
        assert!(!payload.to_string().contains("correct"), "правильные ответы утекли: {payload}");
        assert_eq!(s.state(Some(&token)).await["work"]["myStatus"], "in_progress");

        // Картинка вопроса отдаётся по своему адресу.
        let img = s
            .http
            .get(format!("http://{}/api/work/{}/asset/img", s.base, work.id))
            .send()
            .await
            .unwrap();
        assert_eq!(img.headers()["content-type"], "image/png");
        assert_eq!(img.bytes().await.unwrap().len(), 8);

        // Ответы: неверный вариант отклоняется с понятной ошибкой.
        let (code, body) = s
            .post("/api/work/answer", &token, serde_json::json!({ "questionId": "q1", "optionIds": ["a", "b"] }))
            .await;
        assert_eq!(code, 409);
        assert!(body["error"].as_str().unwrap().contains("только один"));
        for (q, ids) in [("q1", vec!["a"]), ("q2", vec!["d"])] {
            let (code, _) = s
                .post("/api/work/answer", &token, serde_json::json!({ "questionId": q, "optionIds": ids }))
                .await;
            assert_eq!(code, 200);
        }

        // Перезагрузка страницы: открытие возвращает сохранённые ответы.
        let (_, again) = s.post("/api/work/open", &token, serde_json::json!({})).await;
        assert_eq!(again["answers"]["q1"], serde_json::json!(["a"]));

        // Сдача — проверка на сервере: 1 из 3 баллов.
        let (code, _) = s.post("/api/work/submit", &token, serde_json::json!({})).await;
        assert_eq!(code, 200);
        let a = s.journal.attempt(&work.id, &body_participant(&s, &token)).unwrap().unwrap();
        assert_eq!(a.score, Some(1.0));
        assert_eq!(s.state(Some(&token)).await["work"]["myStatus"], "submitted");

        // После сдачи — ни ответов, ни повторного открытия.
        let (code, _) = s
            .post("/api/work/answer", &token, serde_json::json!({ "questionId": "q2", "optionIds": ["d", "f"] }))
            .await;
        assert_eq!(code, 409);
        let (code, _) = s.post("/api/work/open", &token, serde_json::json!({})).await;
        assert_eq!(code, 409);

        // Работа завершена — ученик видит её как сданную, но неактивную.
        s.journal.end_work(&work.id, now_ms()).unwrap();
        let st = s.state(Some(&token)).await;
        assert_eq!(st["work"]["active"], false);
        assert_eq!(st["work"]["myStatus"], "submitted");
    }

    #[tokio::test]
    async fn results_follow_policy_and_hide_correct_answers() {
        use crate::works::{tests::sample_doc, ResultsPolicy, WorkSettings};
        let s = start().await;
        let lesson = s.journal.start_lesson(LessonMode::Open, None, None, 1).unwrap();
        let (_, body) = s.join(serde_json::json!({ "lessonId": lesson.id, "code": lesson.join_code, "name": "Сидоров Олег" })).await;
        let token = body["token"].as_str().unwrap().to_string();
        let settings = WorkSettings { results: ResultsPolicy::Manual, ..Default::default() };
        let work = s.journal.start_work(&lesson.id, &sample_doc(), None, &settings, None, now_ms()).unwrap();

        s.post("/api/work/open", &token, serde_json::json!({})).await;
        s.post("/api/work/answer", &token, serde_json::json!({ "questionId": "q1", "optionIds": ["a"] })).await;
        s.post("/api/work/submit", &token, serde_json::json!({})).await;

        let get_result = || async {
            let res = s
                .http
                .get(format!("http://{}/api/work/result", s.base))
                .header(TOKEN_HEADER, &token)
                .send()
                .await
                .unwrap();
            (res.status().as_u16(), res.json::<serde_json::Value>().await.unwrap())
        };

        // «По кнопке»: до открытия — понятный отказ.
        assert_eq!(s.state(Some(&token)).await["work"]["resultsAvailable"], false);
        let (code, body) = get_result().await;
        assert_eq!(code, 403);
        assert!(body["error"].as_str().unwrap().contains("когда учитель"));

        // Открыты, но работа ещё идёт — балла всё равно нет.
        s.journal.release_results(&work.id, now_ms()).unwrap();
        assert_eq!(s.state(Some(&token)).await["work"]["resultsAvailable"], false);
        assert_eq!(get_result().await.0, 403);
        s.journal.end_work(&work.id, now_ms()).unwrap();
        assert_eq!(s.state(Some(&token)).await["work"]["resultsAvailable"], true);
        let (code, report) = get_result().await;
        assert_eq!(code, 200);
        assert_eq!(report["score"], 1.0);
        assert_eq!(report["grade"], 2);
        // Разбор не включён: никаких деталей вопросов — только балл и счёт верных.
        assert!(report["questions"].as_array().unwrap().is_empty());
        assert_eq!(report["right"], 1);
        // Разбор включён: полный разбор с правильными вариантами.
        let pid = body_participant(&s, &token);
        let work_with_review = {
            let settings = WorkSettings { results: ResultsPolicy::Manual, show_correct: true, ..Default::default() };
            s.journal.start_work(&lesson.id, &sample_doc(), None, &settings, Some(&[pid]), now_ms()).unwrap()
        };
        s.post("/api/work/open", &token, serde_json::json!({})).await;
        s.post("/api/work/answer", &token, serde_json::json!({ "questionId": "q1", "optionIds": ["a"] })).await;
        s.post("/api/work/submit", &token, serde_json::json!({})).await;
        s.journal.release_results(&work_with_review.id, now_ms()).unwrap();
        s.journal.end_work(&work_with_review.id, now_ms()).unwrap();
        let (code, report) = get_result().await;
        assert_eq!(code, 200);
        assert_eq!(report["workId"], work_with_review.id);
        let q1 = report["questions"][0].clone();
        assert_eq!(q1["isCorrect"], true);
        let options = q1["options"].as_array().unwrap();
        assert_eq!(options.iter().filter(|o| o["correct"] == true).count(), 1);
    }

    #[tokio::test]
    async fn short_answer_over_http() {
        use crate::works::{tests::sample_doc_all_types, WorkSettings};
        let s = start().await;
        let lesson = s.journal.start_lesson(LessonMode::Open, None, None, 1).unwrap();
        let (_, body) = s.join(serde_json::json!({ "lessonId": lesson.id, "code": lesson.join_code, "name": "Сидоров Олег" })).await;
        let token = body["token"].as_str().unwrap().to_string();
        let w = s
            .journal
            .start_work(&lesson.id, &sample_doc_all_types(), None, &WorkSettings::default(), None, now_ms())
            .unwrap();

        let (code, payload) = s.post("/api/work/open", &token, serde_json::json!({})).await;
        assert_eq!(code, 200);
        let q3 = payload["questions"].as_array().unwrap().iter().find(|q| q["id"] == "q3").unwrap();
        assert_eq!(q3["type"], "short");
        assert_eq!(q3["options"], serde_json::json!([]));
        assert_eq!(q3["data"], serde_json::json!({ "numeric": false }));
        assert!(!payload.to_string().contains("половина"), "верный ответ утёк: {payload}");

        let (code, _) = s.post("/api/work/answer", &token, serde_json::json!({ "questionId": "q3", "answer": "1/2" })).await;
        assert_eq!(code, 200);
        // Прежний формат поля — для страниц, открытых до обновления.
        let (code, _) = s.post("/api/work/answer", &token, serde_json::json!({ "questionId": "q1", "optionIds": ["a"] })).await;
        assert_eq!(code, 200);
        s.post("/api/work/answer", &token, serde_json::json!({ "questionId": "q4", "answer": ["t"] })).await;

        let (_, again) = s.post("/api/work/open", &token, serde_json::json!({})).await;
        assert_eq!(again["answers"]["q3"], "1/2");

        let (code, _) = s.post("/api/work/submit", &token, serde_json::json!({})).await;
        assert_eq!(code, 200);
        s.journal.end_work(&w.id, now_ms()).unwrap();
        let res = s.http.get(format!("http://{}/api/work/result", s.base)).header(TOKEN_HEADER, &token).send().await.unwrap();
        let report: serde_json::Value = res.json().await.unwrap();
        assert_eq!(report["score"], 3.0);
    }

    /// Р5: пока работа (или другая с тем же тестом) идёт, телефон не получает ни балла, ни верных ответов.
    #[tokio::test]
    async fn key_is_given_only_after_the_work_ends() {
        let s = start().await;
        let lesson = s.journal.start_lesson(LessonMode::Open, None, None, 1).unwrap();
        let (_, body) = s.join(serde_json::json!({ "lessonId": lesson.id, "code": lesson.join_code, "name": "Сидоров Олег" })).await;
        let token = body["token"].as_str().unwrap().to_string();
        let doc = crate::works::tests::sample_doc();
        let settings = crate::works::WorkSettings { show_correct: true, ..Default::default() };
        let w = s.journal.start_work(&lesson.id, &doc, None, &settings, None, now_ms()).unwrap();
        s.post("/api/work/open", &token, serde_json::json!({})).await;
        s.post("/api/work/submit", &token, serde_json::json!({})).await;
        let result = || async {
            let res = s.http.get(format!("http://{}/api/work/result", s.base)).header(TOKEN_HEADER, &token).send().await.unwrap();
            res.json::<serde_json::Value>().await.unwrap()
        };
        let seen = || s.journal.conn().query_row("SELECT report_seen_at IS NOT NULL FROM attempts", [], |r| r.get::<_, bool>(0)).unwrap();
        let hidden = |r: &serde_json::Value| r.as_object().unwrap().keys().collect::<Vec<_>>() == ["error"];
        let available = || async { s.state(Some(&token)).await["work"]["resultsAvailable"].clone() };
        assert!(hidden(&result().await) && !seen(), "работа идёт — нет и балла");
        // Другая группа пишет тот же тест — балл и ключ ждут и её.
        let twin = s.journal.start_work(&lesson.id, &doc, None, &settings, Some(&[]), now_ms()).unwrap();
        s.journal.end_work(&w.id, now_ms()).unwrap();
        assert!(hidden(&result().await) && !seen());
        assert_eq!(available().await, false);
        s.journal.end_work(&twin.id, now_ms()).unwrap();
        let r = result().await;
        assert!(!r["questions"].as_array().unwrap().is_empty() && r["grade"].is_u64() && seen());
        assert_eq!(available().await, true);

        // Копия теста с другими id — тот же тест; чужой тест с той же формулировкой — нет.
        let mut copy = doc.clone();
        for q in &mut copy.questions {
            q.id = format!("копия-{}", q.id);
            q.text = format!(" {} ", q.text.to_uppercase());
        }
        let copied = s.journal.start_work(&lesson.id, &copy, None, &settings, Some(&[]), now_ms()).unwrap();
        assert!(hidden(&result().await));
        s.journal.end_work(&copied.id, now_ms()).unwrap();
        for q in &mut copy.questions {
            q.options[0].text = "другое".into();
        }
        s.journal.start_work(&lesson.id, &copy, None, &settings, Some(&[]), now_ms()).unwrap();
        assert!(!hidden(&result().await));
    }

    /// Одинаковые вопросы узнаются по содержимому и без текста, при любых настройках работ.
    #[tokio::test]
    async fn twin_is_found_by_passage() {
        use crate::works::tests::sample_doc;
        let j = Journal::in_memory().unwrap();
        let lesson = j.start_lesson(LessonMode::Open, None, None, 1).unwrap();
        let mut gaps = sample_doc();
        gaps.questions.truncate(1);
        gaps.questions[0].text.clear();
        gaps.questions[0].kind = "cloze".into();
        gaps.questions[0].options.clear();
        let passage = |id: &str| serde_json::json!({ "passage": format!("Столица — {{{{{id}}}}}"), "gaps": [{ "id": id, "mode": "text", "answers": ["Париж"], "options": [] }] });
        gaps.questions[0].data = passage("g1");
        let a = j.start_work(&lesson.id, &gaps, None, &Default::default(), None, 1).unwrap();
        assert!(!crate::reports::twin_running(&j, &a).unwrap());
        gaps.questions[0].id = "новый".into();
        gaps.questions[0].data = passage("g2");
        let b = j.start_work(&lesson.id, &gaps, None, &Default::default(), Some(&[]), 1).unwrap();
        assert!(crate::reports::twin_running(&j, &a).unwrap());
        j.end_work(&b.id, 2).unwrap();
        assert!(!crate::reports::twin_running(&j, &a).unwrap());
    }

    /// Страница решает по коду, а не по русской фразе: у «приём закончился» он есть, у обычного отказа — нет.
    #[tokio::test]
    async fn closed_work_is_told_by_code() {
        let s = start().await;
        let lesson = s.journal.start_lesson(LessonMode::Open, None, None, 1).unwrap();
        let (_, body) = s.join(serde_json::json!({ "lessonId": lesson.id, "code": lesson.join_code, "name": "Сидоров Олег" })).await;
        let token = body["token"].as_str().unwrap().to_string();
        let doc = crate::works::tests::sample_doc();
        let id = doc.questions[0].id.clone();
        let w = s.journal.start_work(&lesson.id, &doc, None, &Default::default(), None, now_ms()).unwrap();
        s.post("/api/work/open", &token, serde_json::json!({})).await;
        let answer = |option: &'static str| serde_json::json!({ "questionId": id, "answer": [option] });
        let (status, body) = s.post("/api/work/answer", &token, answer("нет-такого")).await;
        assert_eq!((status, body.get("code")), (409, None));
        s.post("/api/work/submit", &token, serde_json::json!({})).await;
        for path in ["/api/work/answer", "/api/work/open"] {
            let (status, body) = s.post(path, &token, answer("a")).await;
            assert_eq!((status, body["code"].as_str()), (409, Some("closed")), "{path}");
        }
        s.journal.end_work(&w.id, now_ms()).unwrap();
        let (status, body) = s.post("/api/work/submit", &token, serde_json::json!({ "workId": w.id })).await;
        assert_eq!((status, body["code"].as_str()), (409, Some("closed")));
    }

    /// Уже подписанный ученик сканирует QR работы — работа выдаётся ему, как и новому.
    #[tokio::test]
    async fn work_qr_lets_a_signed_pupil_in() {
        let s = start().await;
        let lesson = s.journal.start_lesson(LessonMode::Open, None, None, 1).unwrap();
        let (_, body) = s.join(serde_json::json!({ "lessonId": lesson.id, "code": lesson.join_code, "name": "Сидоров Олег" })).await;
        let token = body["token"].as_str().unwrap().to_string();
        let doc = crate::works::tests::sample_doc();
        let w = s.journal.start_work(&lesson.id, &doc, None, &Default::default(), Some(&[]), now_ms()).unwrap();
        let state = |code: String| {
            let (s, token) = (&s, &token);
            async move {
                let req = s.http.get(format!("http://{}/api/state", s.base)).header(TOKEN_HEADER, token).header(CODE_HEADER, code);
                req.send().await.unwrap().json::<serde_json::Value>().await.unwrap()
            }
        };
        assert!(state(lesson.join_code.clone()).await["work"].is_null());
        assert_eq!(state(w.join_code.clone()).await["work"]["id"], w.id.as_str());
        assert_eq!(s.journal.work(&w.id).unwrap().unwrap().assignees.unwrap().len(), 1);
        // Повтор ничего не добавляет, код другой работы не уводит с начатой — и со сданной, пока она идёт.
        state(w.join_code.clone()).await;
        assert_eq!(s.journal.work(&w.id).unwrap().unwrap().assignees.unwrap().len(), 1);
        s.post("/api/work/open", &token, serde_json::json!({})).await;
        let other = s.journal.start_work(&lesson.id, &doc, None, &Default::default(), Some(&[]), now_ms()).unwrap();
        assert_eq!(state(other.join_code.clone()).await["work"]["id"], w.id.as_str());
        s.post("/api/work/submit", &token, serde_json::json!({})).await;
        assert_eq!(state(other.join_code.clone()).await["work"]["id"], w.id.as_str());
        assert_eq!(s.journal.work(&other.id).unwrap().unwrap().assignees.unwrap().len(), 0);
        // Прежняя закончилась — можно писать следующую.
        s.journal.end_work(&w.id, now_ms()).unwrap();
        assert_eq!(state(other.join_code.clone()).await["work"]["id"], other.id.as_str());
    }

    #[tokio::test]
    async fn preliminary_grade_does_not_leave_the_computer() {
        let s = start().await;
        let lesson = s.journal.start_lesson(LessonMode::Open, None, None, 1).unwrap();
        let (_, body) = s.join(serde_json::json!({ "lessonId": lesson.id, "code": lesson.join_code, "name": "Сидоров Олег" })).await;
        let token = body["token"].as_str().unwrap().to_string();
        let mut doc = crate::works::tests::sample_doc();
        let e = &mut doc.questions[1];
        (e.kind, e.options) = ("essay".into(), Vec::new());
        let settings = crate::works::WorkSettings { show_correct: true, ..Default::default() };
        let w = s.journal.start_work(&lesson.id, &doc, None, &settings, None, now_ms()).unwrap();
        s.post("/api/work/open", &token, serde_json::json!({})).await;
        let id = doc.questions[1].id.clone();
        let (code, _) = s.post("/api/work/answer", &token, serde_json::json!({ "questionId": id, "answer": "Потому что" })).await;
        assert_eq!(code, 200);
        s.post("/api/work/submit", &token, serde_json::json!({})).await;
        s.journal.end_work(&w.id, now_ms()).unwrap();
        let result = || async {
            let res = s.http.get(format!("http://{}/api/work/result", s.base)).header(TOKEN_HEADER, &token).send().await.unwrap();
            (res.status().as_u16(), res.json::<serde_json::Value>().await.unwrap())
        };
        let (code, body) = result().await;
        assert_eq!(code, 403);
        assert_eq!(body.as_object().unwrap().keys().collect::<Vec<_>>(), ["error"]);
        let pid = body_participant(&s, &token);
        let attempt = s.journal.attempt(&w.id, &pid).unwrap().unwrap();
        s.journal.review_answer(&w, &attempt, &id, Some(0.5), None, now_ms()).unwrap();
        let (code, body) = result().await;
        assert_eq!((code, body["score"].as_f64()), (200, Some(0.5)));
    }

    #[tokio::test]
    async fn matching_and_ordering_over_http() {
        use crate::works::{
            tests::{matching_question, ordering_question, sample_doc},
            WorkSettings,
        };
        let s = start().await;
        let lesson = s.journal.start_lesson(LessonMode::Open, None, None, 1).unwrap();
        let (_, body) = s.join(serde_json::json!({ "lessonId": lesson.id, "code": lesson.join_code, "name": "Сидоров Олег" })).await;
        let token = body["token"].as_str().unwrap().to_string();
        let mut doc = sample_doc();
        doc.questions = vec![matching_question(), ordering_question()];
        let w = s.journal.start_work(&lesson.id, &doc, None, &WorkSettings::default(), None, now_ms()).unwrap();

        let (code, payload) = s.post("/api/work/open", &token, serde_json::json!({})).await;
        assert_eq!(code, 200);
        let m = &payload["questions"][0];
        assert_eq!(m["type"], "matching");
        assert_eq!(m["data"]["left"].as_array().unwrap().len(), 2);
        assert_eq!(m["data"]["right"].as_array().unwrap().len(), 3);
        for left in m["data"]["left"].as_array().unwrap() {
            assert!(!m["data"]["right"].as_array().unwrap().iter().any(|right| right["id"] == left["id"]), "matching key leaks through IDs");
        }

        assert!(!payload.to_string().contains("pairs"), "правильные пары утекли: {payload}");
        assert_eq!(payload["questions"][1]["data"]["items"].as_array().unwrap().len(), 3);

        let rights = m["data"]["right"].as_array().unwrap();
        let paris = rights.iter().find(|r| r["text"] == "Париж").unwrap()["id"].clone();
        let rome = rights.iter().find(|r| r["text"] == "Рим").unwrap()["id"].clone();
        let (code, _) = s.post("/api/work/answer", &token, serde_json::json!({ "questionId": "m", "answer": { "p1": "p1", "p2": "p2" } })).await;
        assert_eq!(code, 409);
        let (code, _) = s.post("/api/work/answer", &token, serde_json::json!({ "questionId": "m", "answer": { "p1": paris, "p2": rome } })).await;
        assert_eq!(code, 200);
        let (_, restored) = s.post("/api/work/open", &token, serde_json::json!({})).await;
        assert_eq!(restored["answers"]["m"]["p1"], paris);
        assert_eq!(restored["questions"][0]["data"], m["data"]);
        let (code, body) = s
            .post("/api/work/answer", &token, serde_json::json!({ "questionId": "o", "answer": ["i1", "i2"] }))
            .await;
        assert_eq!(code, 409, "{body}");
        let (code, _) = s
            .post("/api/work/answer", &token, serde_json::json!({ "questionId": "o", "answer": ["i1", "i2", "i3"] }))
            .await;
        assert_eq!(code, 200);
        s.post("/api/work/submit", &token, serde_json::json!({})).await;
        s.journal.end_work(&w.id, now_ms()).unwrap();
        let res = s.http.get(format!("http://{}/api/work/result", s.base)).header(TOKEN_HEADER, &token).send().await.unwrap();
        let report: serde_json::Value = res.json().await.unwrap();
        assert_eq!(report["score"], 3.0);
        // Разбор не включён: детали не уходят на телефон вовсе — ключ и не может утечь.
        assert!(report["questions"].as_array().unwrap().is_empty());
        assert_eq!(report["right"], 2);
    }

    #[tokio::test]
    async fn activity_is_deduplicated_persistent_and_scoped_to_attempt() {
        let s = start().await;
        let now = now_ms();
        let lesson = s.journal.start_lesson(LessonMode::Open, None, None, now - 30_000).unwrap();
        let (_, joined) = s.join(serde_json::json!({ "lessonId": lesson.id, "code": lesson.join_code, "name": "Проверка Уходов" })).await;
        let token = joined["token"].as_str().unwrap();
        let w = s.journal.start_work(&lesson.id, &crate::works::tests::sample_doc(), None, &Default::default(), None, now - 20_000).unwrap();
        let pid = body_participant(&s, token);
        s.journal.open_attempt(&w, &pid, now - 15_000).unwrap();
        let events = serde_json::json!({ "workId": w.id, "events": [
            { "id": "hide-1", "at": now - 10_000, "hidden": true },
            { "id": "show-1", "at": now - 5_000, "hidden": false }
        ] });
        assert_eq!(s.post("/api/work/activity", token, events.clone()).await.0, 200);
        assert_eq!(s.post("/api/work/activity", token, events).await.0, 200);
        let view = serde_json::to_value(room::lesson_view(&s.journal, &s.room).unwrap()).unwrap();
        assert_eq!(view["entries"][0]["progress"]["activity"]["count"], 1);
        assert_eq!(view["entries"][0]["progress"]["activity"]["hiddenMs"], 5000);
        assert_eq!(view["entries"][0]["progress"]["activity"]["hidden"], false);
        let forbidden = s.post("/api/work/activity", "invalid", serde_json::json!({ "workId": w.id, "events": [] })).await.0;
        assert_eq!(forbidden, 401);
        assert_ne!(s.post("/api/work/activity", token, serde_json::json!({ "workId": "other", "events": [] })).await.0, 200);
        // An out-of-order retry must not reopen the interval or inflate the counter.
        s.post("/api/work/activity", token, serde_json::json!({ "workId": w.id, "events": [{ "id": "hide-2", "at": now - 9000, "hidden": true }] })).await;
        s.post("/api/work/submit", token, serde_json::json!({})).await;
        let report = crate::history::work_results(&s.journal, &w.id).unwrap();
        let row = serde_json::to_value(&report.rows[0]).unwrap();
        assert_eq!(row["activity"]["count"], 1);
        assert_eq!(row["activity"]["hiddenMs"], 5000);
        s.journal.end_lesson(&lesson.id, now_ms()).unwrap();
        assert_eq!(s.post("/api/work/activity", token, serde_json::json!({ "workId": w.id, "events": [{ "id": "late-show", "at": now - 4000, "hidden": false }] })).await.0, 200, "late visibility delivery must survive lesson completion");
    }

    #[tokio::test]
    async fn late_answers_reach_the_teacher_after_lesson_end() {
        let s = start().await;
        let l = s.journal.start_lesson(LessonMode::Open, None, None, 1).unwrap();
        let (_, body) = s.join(serde_json::json!({ "lessonId": l.id, "name": "Иванов", "code": l.join_code })).await;
        let t = body["token"].as_str().unwrap().to_string();
        let doc = crate::works::tests::sample_doc();
        let w = s.journal.start_work(&l.id, &doc, None, &Default::default(), None, now_ms()).unwrap();
        s.post("/api/work/open", &t, serde_json::json!({})).await;
        let q = doc.questions.iter().find(|q| q.kind == "single").unwrap();
        let right = &q.options.iter().find(|o| o.correct).unwrap().id;
        // Рядом с верным ответом — испорченный: он не должен потерять остальные.
        let req = serde_json::json!({ "workId": w.id, "answers": { q.id.clone(): [right], "x": { "a": [1] } } });
        let (status, body) = s.post("/api/work/late", &t, req.clone()).await;
        assert_eq!((status, &body["open"]), (200, &serde_json::json!(true)));

        s.journal.end_lesson(&l.id, now_ms()).unwrap();
        let (status, body) = s.post("/api/work/late", &t, req.clone()).await;
        assert_eq!((status, body), (200, serde_json::json!({ "open": false, "notCounted": 1 })));
        assert_eq!(s.post("/api/work/late", "чужой", req).await.0, 401);
    }

    #[tokio::test]
    async fn internal_failure_is_retryable_for_the_phone() {
        let s = start().await;
        s.journal.conn().execute_batch("ALTER TABLE participants RENAME TO broken").unwrap();
        let (status, body) = s.post("/api/work/open", "t", serde_json::json!({})).await;
        assert_eq!(status, 500);
        assert!(!body["error"].as_str().unwrap().contains("SELECT"), "{body}");
    }

    #[tokio::test]
    async fn work_requests_need_a_signed_in_phone() {
        let s = start().await;
        let (code, body) = s.post("/api/work/open", "чужой", serde_json::json!({})).await;
        assert_eq!(code, 401);
        assert_eq!(body["error"], "Вы не подписаны в уроке");
    }

    #[tokio::test]
    async fn open_join_errors_are_readable() {
        let s = start().await;
        let lesson = s.journal.start_lesson(LessonMode::Open, None, None, 1).unwrap();
        let (code, body) = s.join(serde_json::json!({ "lessonId": lesson.id, "code": lesson.join_code, "name": " " })).await;
        assert_eq!(code, 409);
        assert_eq!(body["error"], "Введите фамилию и имя");
    }
}
