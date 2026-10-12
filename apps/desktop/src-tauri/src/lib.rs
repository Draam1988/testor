mod error;
mod journal;
mod lessons;
mod net;
mod recent;
mod reports;
mod room;
mod server;
mod test_file;
mod works;

#[cfg(feature = "devserver")]
pub mod devserver;

use error::{AppError, AppResult};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager, State};

/// Текущее время в миллисекундах Unix.
pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Состояние сервера для учеников, доступное командам Tauri.
struct ServerState {
    port: u16,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ServerInfo {
    port: u16,
    addresses: Vec<net::NetAddress>,
}

#[tauri::command]
fn server_info(state: State<ServerState>) -> ServerInfo {
    ServerInfo {
        port: state.port,
        addresses: net::addresses(state.port),
    }
}

#[tauri::command]
fn qr_svg(text: String) -> Result<String, String> {
    use qrcode::{render::svg, QrCode};
    let code = QrCode::new(text.as_bytes()).map_err(|e| e.to_string())?;
    Ok(code
        .render::<svg::Color>()
        .min_dimensions(240, 240)
        .quiet_zone(false)
        .build())
}

#[tauri::command]
fn test_open(app: AppHandle, path: String) -> AppResult<test_file::TestDoc> {
    let doc = test_file::load(&PathBuf::from(&path))?;
    recent::touch(&app, &path, &doc.title, now_ms())?;
    Ok(doc)
}

#[tauri::command]
fn test_save(app: AppHandle, path: String, doc: test_file::TestDoc) -> AppResult<test_file::TestDoc> {
    let saved = test_file::save(&PathBuf::from(&path), &doc, now_ms())?;
    recent::touch(&app, &path, &saved.title, now_ms())?;
    Ok(saved)
}

#[tauri::command]
fn recent_list(app: AppHandle) -> AppResult<Vec<recent::RecentTest>> {
    recent::list(&app)
}

#[tauri::command]
fn recent_remove(app: AppHandle, path: String) -> AppResult<()> {
    recent::remove(&app, &path)
}

/// Папка для тестов по умолчанию: «Документы/Тестор».
#[tauri::command]
fn tests_dir(app: AppHandle) -> AppResult<String> {
    let dir = app.path().document_dir()?.join("Тестор");
    std::fs::create_dir_all(&dir)?;
    dir.into_os_string()
        .into_string()
        .map_err(|_| AppError::new("Некорректный путь к папке документов"))
}

// ── Журнал: классы и ученики ───────────────────────────────────────────

#[tauri::command]
fn classes_list(j: State<Arc<journal::Journal>>) -> AppResult<Vec<journal::Class>> {
    j.classes()
}

#[tauri::command]
fn class_create(j: State<Arc<journal::Journal>>, name: String) -> AppResult<journal::Class> {
    j.create_class(&name, now_ms())
}

#[tauri::command]
fn class_rename(j: State<Arc<journal::Journal>>, id: String, name: String) -> AppResult<()> {
    j.rename_class(&id, &name)
}

#[tauri::command]
fn class_delete(j: State<Arc<journal::Journal>>, id: String) -> AppResult<()> {
    j.delete_class(&id)
}

#[tauri::command]
fn students_list(j: State<Arc<journal::Journal>>, class_id: String) -> AppResult<Vec<journal::Student>> {
    j.students(&class_id)
}

#[tauri::command]
fn students_add(
    j: State<Arc<journal::Journal>>,
    class_id: String,
    names: Vec<String>,
) -> AppResult<journal::AddStudentsResult> {
    j.add_students(&class_id, &names, now_ms())
}

#[tauri::command]
fn student_rename(j: State<Arc<journal::Journal>>, id: String, name: String) -> AppResult<()> {
    j.rename_student(&id, &name)
}

#[tauri::command]
fn student_delete(j: State<Arc<journal::Journal>>, id: String) -> AppResult<()> {
    j.delete_student(&id)
}

// ── Урок ───────────────────────────────────────────────────────────────

/// Урок, забытый открытым дольше этого времени, при запуске программы завершается.
const STALE_LESSON_MS: u64 = 12 * 60 * 60 * 1000;

#[tauri::command]
fn lesson_start(
    j: State<Arc<journal::Journal>>,
    room: State<Arc<room::Room>>,
    mode: lessons::LessonMode,
    class_id: Option<String>,
) -> AppResult<lessons::Lesson> {
    let lesson = j.start_lesson(mode, class_id.as_deref(), now_ms())?;
    room.broadcast(room::RoomEvent::LessonStarted);
    Ok(lesson)
}

#[tauri::command]
fn lesson_end(j: State<Arc<journal::Journal>>, room: State<Arc<room::Room>>) -> AppResult<()> {
    if let Some(lesson) = j.active_lesson()? {
        // Идущая работа закрывается и проверяется по сохранённым ответам.
        if let Some(work) = j.active_work()? {
            j.end_work(&work.id, now_ms())?;
        }
        j.end_lesson(&lesson.id, now_ms())?;
        room.broadcast(room::RoomEvent::LessonEnded);
    }
    Ok(())
}

/// Новый урок для «Раздать», если урок ещё не идёт.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct NewLesson {
    mode: lessons::LessonMode,
    class_id: Option<String>,
}

/// Запуск работы: в идущем уроке или, для «Раздать», в новом уроке.
/// Тест проверяется до начала урока, чтобы не создавать урок без работы.
#[tauri::command]
fn work_start(
    j: State<Arc<journal::Journal>>,
    room: State<Arc<room::Room>>,
    doc: test_file::TestDoc,
    source_path: Option<String>,
    settings: works::WorkSettings,
    new_lesson: Option<NewLesson>,
) -> AppResult<works::Work> {
    works::validate_test(&doc)?;
    let lesson = match (j.active_lesson()?, new_lesson) {
        (Some(lesson), _) => lesson,
        (None, Some(n)) => {
            let lesson = j.start_lesson(n.mode, n.class_id.as_deref(), now_ms())?;
            room.broadcast(room::RoomEvent::LessonStarted);
            lesson
        }
        (None, None) => return Err(AppError::new("Урок не идёт — начните урок")),
    };
    let work = j.start_work(&lesson.id, &doc, source_path.as_deref(), &settings, now_ms())?;
    room.broadcast(room::RoomEvent::WorkStarted);
    Ok(work)
}

#[tauri::command]
fn work_end(j: State<Arc<journal::Journal>>, room: State<Arc<room::Room>>) -> AppResult<()> {
    if let Some(work) = j.active_work()? {
        j.end_work(&work.id, now_ms())?;
        room.broadcast(room::RoomEvent::WorkEnded);
    }
    Ok(())
}

#[tauri::command]
fn work_extend(j: State<Arc<journal::Journal>>, room: State<Arc<room::Room>>, minutes: u32) -> AppResult<()> {
    let work = j.active_work()?.ok_or_else(|| AppError::new("Работа не идёт"))?;
    j.extend_work(&work.id, minutes)?;
    room.broadcast(room::RoomEvent::TimeChanged);
    Ok(())
}

#[tauri::command]
fn lesson_view(
    j: State<Arc<journal::Journal>>,
    room: State<Arc<room::Room>>,
) -> AppResult<Option<room::LessonView>> {
    room::lesson_view(&j, &room)
}

#[tauri::command]
fn participant_remove(
    j: State<Arc<journal::Journal>>,
    room: State<Arc<room::Room>>,
    participant_id: String,
) -> AppResult<()> {
    j.remove_participant(&participant_id)?;
    room.broadcast(room::RoomEvent::Kicked { participant_id });
    Ok(())
}

#[tauri::command]
fn work_release_results(j: State<Arc<journal::Journal>>, room: State<Arc<room::Room>>, work_id: String) -> AppResult<()> {
    j.release_results(&work_id, now_ms())?;
    room.broadcast(room::RoomEvent::ResultsReleased);
    Ok(())
}

#[tauri::command]
fn work_stats(j: State<Arc<journal::Journal>>, work_id: String) -> AppResult<Vec<reports::QuestionStat>> {
    let work = j.work(&work_id)?.ok_or_else(|| AppError::new("Работа не найдена"))?;
    reports::question_stats(&j, &work)
}

/// Разбор попытки ученика для учителя — с правильными ответами.
#[tauri::command]
fn attempt_detail(
    j: State<Arc<journal::Journal>>,
    work_id: String,
    participant_id: String,
) -> AppResult<reports::AttemptReport> {
    let work = j.work(&work_id)?.ok_or_else(|| AppError::new("Работа не найдена"))?;
    let attempt = j
        .attempt(&work_id, &participant_id)?
        .ok_or_else(|| AppError::new("Ученик не открывал эту работу"))?;
    let name = j.participant(&participant_id)?.map(|p| p.name).unwrap_or_default();
    reports::attempt_report(&j, &work, &attempt, &name, true)
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let journal = Arc::new(journal::Journal::open(&app.path().app_data_dir()?.join("journal.db"))?);
            journal.end_stale_lessons(now_ms(), STALE_LESSON_MS)?;
            let room = room::Room::new(Some(app.handle().clone()));
            app.manage(journal.clone());
            app.manage(room.clone());

            let listener = server::bind()?;
            let port = listener.local_addr()?.port();
            app.manage(ServerState { port });
            server::spawn(listener, server::ServerCtx { app: Some(app.handle().clone()), journal, room });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            server_info,
            qr_svg,
            test_open,
            test_save,
            recent_list,
            recent_remove,
            tests_dir,
            classes_list,
            class_create,
            class_rename,
            class_delete,
            students_list,
            students_add,
            student_rename,
            student_delete,
            lesson_start,
            lesson_end,
            lesson_view,
            participant_remove,
            work_start,
            work_end,
            work_extend,
            work_release_results,
            work_stats,
            attempt_detail
        ])
        .run(tauri::generate_context!())
        .expect("ошибка запуска Тестора");
}
