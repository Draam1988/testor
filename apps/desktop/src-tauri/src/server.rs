//! Локальный веб-сервер для телефонов учеников: отдаёт вшитый сайт и API.

use axum::{
    extract::{ConnectInfo, State},
    http::{header, HeaderMap, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use rust_embed::RustEmbed;
use serde::Serialize;
use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use tauri::{AppHandle, Emitter};

use crate::now_ms;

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

pub fn spawn(listener: TcpListener, app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let router = Router::new()
            .route("/api/ping", get(ping))
            .fallback(static_file)
            .with_state(app);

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
    State(app): State<AppHandle>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Json<PingResponse> {
    let user_agent = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let _ = app.emit(
        "device-connected",
        DeviceConnected {
            ip: addr.ip().to_string(),
            user_agent,
            at: now_ms(),
        },
    );
    Json(PingResponse {
        app: "testor",
        version: env!("CARGO_PKG_VERSION"),
        server_time: now_ms(),
    })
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
