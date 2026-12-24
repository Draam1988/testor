mod matching_public;
mod activity;
mod answer;
mod answer_check;
mod backups;
mod connection;
mod drafts;
mod episodes;
mod error;
mod foreign;
mod grading_v1;
mod history;
mod journal;
mod late_answers;
mod lessons;
mod library;
mod net;
#[cfg(test)]
mod load_tests;
#[cfg(test)]
mod race_tests;
mod recent;
mod reports;
mod resets;
mod scores;
mod room;
mod server;
mod sockets;
mod signals;
mod test_file;
mod works;
mod xlsx_io;

#[cfg(feature = "devserver")]
pub mod devserver;

use error::{AppError, AppResult};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager, State};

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

/// Почему программа не смогла начать работу. Пока это не `None`, окно показывает только
/// экран с объяснением: журнала и сервера ещё нет, остальные команды недоступны.
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct StartupProblem {
    kind: &'static str,
    message: String,
    folder: String,
}

struct Startup(Mutex<Option<StartupProblem>>);

fn journal_path(app: &AppHandle) -> AppResult<PathBuf> {
    Ok(app.path().app_data_dir()?.join("journal.db"))
}

/// Открывает журнал и запускает сервер для учеников.
fn start_services(app: &AppHandle) -> AppResult<()> {
    let journal = Arc::new(backups::open(&journal_path(app)?)?);
    let listener = server::bind()?;
    let port = listener.local_addr()?.port();
    // Забытый старый урок — не повод не пустить учителя к журналу: его можно завершить вручную.
    if let Err(e) = journal.end_stale_lessons(now_ms(), STALE_LESSON_MS) {
        if e.1 == error::ErrorKind::Damaged {
            return Err(e);
        }
        eprintln!("не удалось закрыть старый урок: {e}");
    }
    backups::watch(journal.clone());
    let room = room::Room::new(Some(app.clone()));
    app.manage(journal.clone());
    app.manage(room.clone());
    app.manage(ServerState { port });
    server::spawn(listener, server::ServerCtx { app: Some(app.clone()), journal, room });
    Ok(())
}

/// Пробует запустить программу и запоминает, что помешало.
fn try_start(app: &AppHandle) -> Option<StartupProblem> {
    let state = app.state::<Startup>();
    let mut problem = state.0.lock().unwrap_or_else(|e| e.into_inner());
    if app.try_state::<ServerState>().is_none() {
        *problem = start_services(app).err().map(|e| StartupProblem {
            kind: match e.1 {
                error::ErrorKind::Damaged => "damaged",
                error::ErrorKind::Newer => "newer",
                _ => "other",
            },
            message: e.0,
            folder: app.path().app_data_dir().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default(),
        });
    }
    problem.clone()
}

#[tauri::command]
fn startup_problem(state: State<Startup>) -> Option<StartupProblem> {
    state.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

#[tauri::command]
fn startup_retry(app: AppHandle) -> Option<StartupProblem> {
    try_start(&app)
}

/// Повреждённый журнал отложить в сторону и начать новый.
#[tauri::command]
fn startup_new_journal(app: AppHandle) -> AppResult<Option<StartupProblem>> {
    if app.try_state::<ServerState>().is_none() {
        let _starting = app.state::<Startup>();
        let _starting = _starting.0.lock().unwrap_or_else(|e| e.into_inner());
        backups::start_new(&journal_path(&app)?)?;
    }
    Ok(try_start(&app))
}

#[tauri::command(async)]
fn backups_list(app: AppHandle) -> AppResult<backups::Copies> {
    Ok(backups::list(&journal_path(&app)?))
}

/// Вернуть журнал к копии — и из работающей программы, и с экрана о повреждённом журнале.
#[tauri::command(async)]
fn backup_restore(app: AppHandle, name: String) -> AppResult<Option<StartupProblem>> {
    let Some(journal) = app.try_state::<Arc<journal::Journal>>() else {
        {
            // Одновременное «Попробовать ещё раз» не должно открыть наполовину заменённый журнал.
            let startup = app.state::<Startup>();
            let _starting = startup.0.lock().unwrap_or_else(|e| e.into_inner());
            backups::restore_damaged(&journal_path(&app)?, &name, now_ms())?;
        }
        return Ok(try_start(&app));
    };
    journal.restore(&name, now_ms())?;
    app.state::<Arc<room::Room>>().broadcast(room::RoomEvent::LessonEnded);
    Ok(None)
}

/// Показать папку с журналом и копиями в Finder / Проводнике.
#[tauri::command]
fn open_data_folder(app: AppHandle) -> AppResult<()> {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    std::process::Command::new(program).arg(app.path().app_data_dir()?).spawn()?;
    Ok(())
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

/// Долгое чтение — в отдельном потоке: рабочих потоков tokio столько, сколько ядер, и на них же сервер телефонов.
async fn apart<T: Send + 'static>(read: impl FnOnce() -> AppResult<T> + Send + 'static) -> AppResult<T> {
    tauri::async_runtime::spawn_blocking(read).await?
}

#[tauri::command]
async fn test_open(app: AppHandle, path: String) -> AppResult<test_file::TestDoc> {
    apart(move || {
        let doc = test_file::load(&PathBuf::from(&path))?;
        remember(&app, &path, &doc.title);
        Ok(doc)
    })
    .await
}

#[tauri::command]
fn test_save(app: AppHandle, path: String, doc: test_file::TestDoc) -> AppResult<test_file::TestDoc> {
    let saved = test_file::save(&PathBuf::from(&path), &doc, now_ms())?;
    remember(&app, &path, &saved.title);
    Ok(saved)
}

/// Список недавних — удобство: его сбой не должен выглядеть как «тест не открылся» или «не сохранился».
fn remember(app: &AppHandle, path: &str, title: &str) {
    if let Err(e) = recent::touch(app, path, title, now_ms()) {
        eprintln!("список недавних тестов не записан: {e}");
    }
}

/// Папка черновиков: рядом с настройками программы.
fn drafts_dir(app: &AppHandle) -> AppResult<PathBuf> {
    Ok(app.path().app_data_dir()?.join("drafts"))
}

#[tauri::command]
fn draft_save(app: AppHandle, draft: drafts::Draft) -> AppResult<()> {
    drafts::save(&drafts_dir(&app)?, &draft)
}

#[tauri::command]
fn draft_load(app: AppHandle, key: String) -> AppResult<Option<drafts::Draft>> {
    drafts::load(&drafts_dir(&app)?, &key)
}

#[tauri::command]
fn draft_remove(app: AppHandle, key: String) -> AppResult<()> {
    drafts::remove(&drafts_dir(&app)?, &key)
}

#[tauri::command]
fn drafts_new(app: AppHandle) -> AppResult<Vec<drafts::DraftInfo>> {
    drafts::list_homeless(&drafts_dir(&app)?)
}

/// Удаляет файл теста с диска (журнал проведённых работ не затрагивается — у него своя копия теста).
#[tauri::command]
fn test_delete(app: AppHandle, path: String) -> AppResult<()> {
    let p = PathBuf::from(&path);
    if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("test")) {
        return Err(error::AppError::new("Это не файл теста"));
    }
    match std::fs::remove_file(&p) {
        Ok(()) => {}
        // Файл уже удалён вручную — просто убираем из списков.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(error::AppError::new(format!("Не удалось удалить файл: {e}"))),
    }
    let _ = recent::remove(&app, &path);
    let _ = drafts::remove(&drafts_dir(&app)?, &path);
    Ok(())
}

#[tauri::command]
fn recent_list(app: AppHandle) -> AppResult<Vec<recent::RecentTest>> {
    recent::list(&app)
}

#[tauri::command]
fn recent_remove(app: AppHandle, path: String) -> AppResult<()> {
    recent::remove(&app, &path)
}

fn tests_dir_path(app: &AppHandle) -> AppResult<PathBuf> {
    let dir = app.path().document_dir()?.join("Тестор");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// Папка для тестов по умолчанию: «Документы/Тестор».
#[tauri::command]
fn tests_dir(app: AppHandle) -> AppResult<String> {
    tests_dir_path(&app)?
        .into_os_string()
        .into_string()
        .map_err(|_| AppError::new("Некорректный путь к папке документов"))
}

/// Библиотека тестов: папка «Документы/Тестор» + недавно открытые из других мест.
#[tauri::command]
async fn library_list(app: AppHandle) -> AppResult<Vec<library::LibraryItem>> {
    apart(move || {
        let extra: Vec<String> = recent::list(&app)?.into_iter().filter(|r| r.exists).map(|r| r.path).collect();
        library::list(&app.state::<Arc<journal::Journal>>(), &tests_dir_path(&app)?, &extra)
    })
    .await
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
    room_code_id: Option<String>,
) -> AppResult<lessons::Lesson> {
    let lesson = j.start_lesson(mode, class_id.as_deref(), room_code_id.as_deref(), now_ms())?;
    room.broadcast(room::RoomEvent::LessonStarted);
    Ok(lesson)
}

#[tauri::command]
fn lesson_end(j: State<Arc<journal::Journal>>, room: State<Arc<room::Room>>) -> AppResult<()> {
    if let Some(lesson) = j.active_lesson()? {
        j.end_lesson(&lesson.id, now_ms())?;
        room.broadcast(room::RoomEvent::LessonEnded);
    }
    Ok(())
}

/// Запуск работы: в идущем уроке или, для «Раздать», в новом.
#[tauri::command]
fn work_start(
    j: State<Arc<journal::Journal>>,
    room: State<Arc<room::Room>>,
    doc: test_file::TestDoc,
    source_path: Option<String>,
    settings: works::WorkSettings,
    assignees: Option<Vec<String>>,
    new_lesson: Option<works::NewLesson>,
) -> AppResult<works::Work> {
    let settings = settings.for_launch();
    let done = j.launch_work(&doc, source_path.as_deref(), &settings, assignees.as_deref(), new_lesson.as_ref(), now_ms())?;
    if done.lesson_ended {
        room.broadcast(room::RoomEvent::LessonEnded);
    }
    if done.lesson_started {
        room.broadcast(room::RoomEvent::LessonStarted);
    }
    room.broadcast(room::RoomEvent::WorkStarted);
    Ok(done.work)
}

#[tauri::command]
fn work_end(j: State<Arc<journal::Journal>>, room: State<Arc<room::Room>>, work_id: String) -> AppResult<()> {
    j.end_work(&work_id, now_ms())?;
    room.broadcast(room::RoomEvent::WorkEnded);
    Ok(())
}

#[tauri::command]
fn work_extend(
    j: State<Arc<journal::Journal>>,
    room: State<Arc<room::Room>>,
    work_id: String,
    minutes: i32,
) -> AppResult<()> {
    j.extend_work(&work_id, minutes, now_ms())?;
    room.broadcast(room::RoomEvent::TimeChanged);
    Ok(())
}

#[tauri::command(async)]
fn lesson_view(
    j: State<Arc<journal::Journal>>,
    room: State<Arc<room::Room>>,
) -> AppResult<Option<room::LessonView>> {
    room::lesson_view(&j, &room)
}

/// Идёт ли урок — для шапки окна, без чтения пульта.
#[tauri::command(async)]
fn lesson_live(j: State<Arc<journal::Journal>>) -> AppResult<Option<lessons::Lesson>> {
    j.active_lesson()
}

/// «Новый QR»: новый код урока. Подключённые остаются, старый QR больше не пускает.
#[tauri::command]
fn lesson_new_code(j: State<Arc<journal::Journal>>, room: State<Arc<room::Room>>) -> AppResult<String> {
    let code = j.new_lesson_code()?;
    room.notify_teacher();
    Ok(code)
}

/// «Новый QR» работы: старый QR этой работы перестаёт пускать.
#[tauri::command]
fn work_new_code(j: State<Arc<journal::Journal>>, room: State<Arc<room::Room>>, work_id: String) -> AppResult<String> {
    let code = j.new_work_code(&work_id)?;
    room.notify_teacher();
    Ok(code)
}

// ── Коды кабинетов ─────────────────────────────────────────────────────

#[tauri::command]
fn room_codes_list(j: State<Arc<journal::Journal>>) -> AppResult<Vec<lessons::RoomCode>> {
    j.room_codes()
}

#[tauri::command]
fn room_code_create(j: State<Arc<journal::Journal>>, label: String, code: Option<String>) -> AppResult<lessons::RoomCode> {
    j.room_code_create(&label, code.as_deref(), now_ms())
}

#[tauri::command]
fn room_code_rename(j: State<Arc<journal::Journal>>, id: String, label: String) -> AppResult<()> {
    j.room_code_rename(&id, &label)
}

#[tauri::command]
fn room_code_delete(j: State<Arc<journal::Journal>>, id: String) -> AppResult<()> {
    j.room_code_delete(&id)
}

#[tauri::command]
fn participant_remove(
    j: State<Arc<journal::Journal>>,
    room: State<Arc<room::Room>>,
    participant_id: String,
    start_over_work: Option<String>,
) -> AppResult<()> {
    if let Some(work_id) = start_over_work {
        j.remove_and_discard(&participant_id, &work_id)?;
    } else {
        j.remove_participant(&participant_id)?;
    }
    room.broadcast(room::RoomEvent::Kicked { participant_id });
    Ok(())
}

/// «Проснись!»: ученику показывается «ВНИМАНИЕ» пару секунд, счётчик предупреждений ученика растёт.
#[tauri::command]
fn participant_wake_up(
    j: State<Arc<journal::Journal>>,
    room: State<Arc<room::Room>>,
    participant_id: String,
) -> AppResult<()> {
    j.warn_participant(&participant_id)?;
    room.broadcast(room::RoomEvent::WakeUp { participant_id });
    Ok(())
}

#[tauri::command]
fn work_release_results(j: State<Arc<journal::Journal>>, room: State<Arc<room::Room>>, work_id: String) -> AppResult<()> {
    j.release_results(&work_id, now_ms())?;
    room.broadcast(room::RoomEvent::ResultsReleased);
    Ok(())
}

/// Системный диалог печати окна (в WKWebView `window.print()` может не открыть диалог).
#[tauri::command]
fn print_window(window: tauri::WebviewWindow) -> AppResult<()> {
    window.print()?;
    Ok(())
}

/// Тест целиком — в один файл Excel (все данные, картинки и варианты).
#[tauri::command]
fn xlsx_export(doc: test_file::TestDoc, path: String) -> AppResult<()> {
    xlsx_io::export(&doc, &PathBuf::from(path))
}

/// Читает таблицу Excel в новый тест (в файл не сохраняется) и сообщает, что пришлось угадать.
#[tauri::command]
async fn xlsx_import(path: String) -> AppResult<xlsx_io::Imported> {
    apart(move || xlsx_io::import(&PathBuf::from(path), now_ms())).await
}

/// Подсказки из журнала по вопросам теста, который уже проводился.
#[tauri::command]
fn question_history(
    j: State<Arc<journal::Journal>>,
    path: String,
    doc: test_file::TestDoc,
) -> AppResult<Vec<history::QuestionHistory>> {
    history::question_history(&j, &path, &doc)
}

/// Очередь проверки развёрнутых ответов работы.
#[tauri::command]
fn review_queue(j: State<Arc<journal::Journal>>, work_id: String) -> AppResult<Vec<reports::ReviewItem>> {
    let work = j.work(&work_id)?.ok_or_else(|| error::AppError::new("Работа не найдена"))?;
    reports::review_queue(&j, &work)
}

/// Учитель оценивает (или снимает оценку — `score` = null) развёрнутый ответ.
#[tauri::command]
fn review_answer(
    j: State<Arc<journal::Journal>>,
    room: State<Arc<room::Room>>,
    work_id: String,
    participant_id: String,
    question_id: String,
    score: Option<f64>,
    comment: Option<String>,
) -> AppResult<()> {
    let work = j.work(&work_id)?.ok_or_else(|| error::AppError::new("Работа не найдена"))?;
    let attempt = j
        .attempt(&work.id, &participant_id)?
        .ok_or_else(|| error::AppError::new("У ученика нет работы"))?;
    j.review_answer(&work, &attempt, &question_id, score, comment.as_deref(), now_ms())?;
    // Телефоны перечитают состояние: результат мог стать готовым.
    room.broadcast(room::RoomEvent::ResultsReleased);
    room.notify_teacher();
    Ok(())
}

#[tauri::command(async)]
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
    let participant = j.participant(&participant_id)?;
    let name = participant.as_ref().map(|p| p.name.clone()).unwrap_or_default();
    let mut report = reports::attempt_report(&j, &work, &attempt, &name, true)?;
    report.late = reports::late_reports(&j, &work, &attempt)?;
    report.warnings_shown = participant.and_then(|p| p.warnings_shown);
    report.watch = Some(j.watch(&attempt, &work, now_ms())?);
    Ok(report)
}

/// Решение учителя по ответу, пришедшему после конца работы.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct LateDecision {
    question_id: String,
    sender_id: String,
    accept: bool,
    seen_until: u64,
}

/// Засчитать (или нет) ответ, пришедший после конца работы.
#[tauri::command]
fn late_answer_decide(
    j: State<Arc<journal::Journal>>,
    room: State<Arc<room::Room>>,
    work_id: String,
    participant_id: String,
    decision: LateDecision,
) -> AppResult<()> {
    let d = decision;
    j.decide_late(&work_id, &participant_id, &d.question_id, &d.sender_id, d.accept, d.seen_until)?;
    room.broadcast(room::RoomEvent::ResultsReleased);
    room.notify_teacher();
    Ok(())
}

// ── Журнал работ ───────────────────────────────────────────────────────

#[tauri::command]
async fn history_overview(app: AppHandle) -> AppResult<Vec<history::LessonSummary>> {
    apart(move || history::overview(&app.state::<Arc<journal::Journal>>())).await
}

#[tauri::command]
fn history_classes(j: State<Arc<journal::Journal>>) -> AppResult<Vec<history::JournalClass>> {
    history::journal_classes(&j)
}

/// Журнал класса «ученики × работы»; без класса — открытые уроки.
#[tauri::command]
fn history_class(j: State<Arc<journal::Journal>>, class_id: Option<String>) -> AppResult<history::ClassJournal> {
    history::class_journal(&j, class_id.as_deref())
}

#[tauri::command]
fn history_work(j: State<Arc<journal::Journal>>, work_id: String) -> AppResult<history::WorkResults> {
    history::work_results(&j, &work_id)
}

#[tauri::command]
fn history_export_xlsx(j: State<Arc<journal::Journal>>, work_id: String, started: String, path: String) -> AppResult<()> {
    history::export_xlsx(&j, &work_id, &started, &PathBuf::from(path))
}

#[tauri::command]
fn history_export_class_xlsx(
    j: State<Arc<journal::Journal>>,
    class_id: Option<String>,
    works: Vec<history::ClassExportWork>,
    path: String,
) -> AppResult<()> {
    history::export_class_xlsx(&j, class_id.as_deref(), &works, &PathBuf::from(path))
}

// ── Открытие .test двойным щелчком ────────────────────────────────────────

/// Файлы тестов, которые попросили открыть (аргументы запуска, двойной щелчок),
/// пока окно их не забрало.
struct OpenedFiles(Mutex<Vec<String>>);

/// Событие для окна: появились файлы для открытия — забрать командой `take_opened_files`.
const OPEN_FILES_EVENT: &str = "open-files";

fn test_paths(args: impl IntoIterator<Item = String>) -> Vec<String> {
    args.into_iter()
        .filter(|a| a.to_lowercase().ends_with(".test") && PathBuf::from(a).is_file())
        .collect()
}

fn queue_files(app: &AppHandle, files: Vec<String>) {
    if files.is_empty() {
        return;
    }
    if let Some(state) = app.try_state::<OpenedFiles>() {
        state.0.lock().unwrap_or_else(|e| e.into_inner()).extend(files);
    }
    let _ = app.emit(OPEN_FILES_EVENT, ());
}

#[tauri::command]
fn take_opened_files(state: State<OpenedFiles>) -> Vec<String> {
    std::mem::take(&mut *state.0.lock().unwrap_or_else(|e| e.into_inner()))
}

#[tauri::command(async)]
fn history_delete_work(j: State<Arc<journal::Journal>>, work_id: String) -> AppResult<()> {
    j.deleting(|j| j.delete_work(&work_id))
}

#[tauri::command(async)]
fn history_delete_lesson(j: State<Arc<journal::Journal>>, lesson_id: String) -> AppResult<()> {
    j.deleting(|j| j.delete_lesson(&lesson_id))
}

/// Очистить журнал: уроки старше `older_than_days` дней (все завершённые — если не указано).
#[tauri::command(async)]
fn history_clear(j: State<Arc<journal::Journal>>, older_than_days: Option<u32>) -> AppResult<u32> {
    let before = older_than_days.map(|d| now_ms().saturating_sub(u64::from(d) * 86_400_000));
    j.deleting(|j| j.clear_history(before))
}

pub fn run() {
    tauri::Builder::default()
        // Вторая копия программы не запускается (иначе две копии делят порт и путают учеников):
        // вместо этого первая выходит на передний план и открывает переданный файл.
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_focus();
            }
            queue_files(app, test_paths(argv.into_iter().skip(1)));
        }))
        .plugin(tauri_plugin_dialog::init())
        .manage(OpenedFiles(Mutex::new(test_paths(std::env::args().skip(1)))))
        .setup(|app| {
            // Ошибка здесь не должна закрывать программу: окно объяснит, что случилось.
            if let Some(p) = try_start(app.handle()) {
                eprintln!("программа не начала работу: {}", p.message);
            }
            Ok(())
        })
        // До создания окна: экран запуска спрашивает о сбое сразу.
        .manage(Startup(Mutex::new(None)))
        .invoke_handler(tauri::generate_handler![
            startup_problem,
            startup_retry,
            startup_new_journal,
            open_data_folder,
            backups_list,
            backup_restore,
            server_info,
            qr_svg,
            test_open,
            test_save,
            recent_list,
            test_delete,
            recent_remove,
            tests_dir,
            library_list,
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
            lesson_live,
            participant_remove,
            participant_wake_up,
            lesson_new_code,
            room_codes_list,
            room_code_create,
            room_code_rename,
            room_code_delete,
            work_start,
            work_end,
            work_extend,
            work_new_code,
            work_release_results,
            work_stats,
            draft_save,
            draft_load,
            draft_remove,
            drafts_new,
            review_queue,
            question_history,
            xlsx_export,
            xlsx_import,
            print_window,
            review_answer,
            attempt_detail,
            late_answer_decide,
            history_overview,
            history_class,
            history_classes,
            history_work,
            history_export_xlsx,
            history_export_class_xlsx,
            history_delete_work,
            history_delete_lesson,
            history_clear,
            take_opened_files
        ])
        .build(tauri::generate_context!())
        .expect("ошибка запуска Тестора")
        .run(|_app, _event| {
            // macOS передаёт открываемые файлы событием, а не аргументами запуска.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Opened { urls } = _event {
                let files: Vec<String> = urls
                    .into_iter()
                    .filter_map(|u| u.to_file_path().ok())
                    .filter_map(|p| p.into_os_string().into_string().ok())
                    .collect();
                queue_files(_app, test_paths(files));
            }
        });
}
