//! Журнал проведённых работ: уроки, итоги работ, таблица результатов, выгрузка в Excel.

use crate::error::{AppError, AppResult};
use crate::journal::{sort_key, Journal};
use crate::lessons::{Lesson, LessonMode};
use crate::reports::attempt_report;
use crate::test_file::TestDoc;
use crate::works::{percent, AttemptStatus, Work};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct WorkSummary {
    pub work: Work,
    pub subject: String,
    /// Сколько учеников открыли работу.
    pub participants: u32,
    /// Сколько сдали или были закрыты по времени.
    pub finished: u32,
    /// Сколько работ ждут проверки развёрнутых ответов.
    pub pending: u32,
    /// У скольких учеников есть ответы после конца работы, по которым учитель не решил.
    pub late: u32,
    /// Средний процент без работ, которые ждут проверки: их балл ещё не окончательный.
    pub avg_percent: Option<f64>,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct LessonSummary {
    pub lesson: Lesson,
    pub works: Vec<WorkSummary>,
}

/// Уроки с работами — для экрана «Журнал».
pub fn overview(journal: &Journal) -> AppResult<Vec<LessonSummary>> {
    journal
        .lessons_with_works(u32::MAX)?
        .into_iter()
        .map(|lesson| {
            let works = journal
                .lesson_works(&lesson.id)?
                .into_iter()
                .map(|work| {
                    let progress = journal.work_progress(&work)?;
                    let subject = journal.work_doc(&work.id)?.subject.trim().to_owned();
                    let percents: Vec<f64> = progress
                        .iter()
                        .filter(|p| !p.pending_review)
                        .filter_map(|p| p.score.map(|s| percent(s, p.max_score)))
                        .collect();
                    let avg = (!percents.is_empty()).then(|| percents.iter().sum::<f64>() / percents.len() as f64);
                    Ok(WorkSummary {
                        participants: progress.len() as u32,
                        finished: progress.iter().filter(|p| p.status != AttemptStatus::InProgress).count() as u32,
                        pending: progress.iter().filter(|p| p.pending_review).count() as u32,
                        late: progress.iter().filter(|p| p.late_answers > 0).count() as u32,
                        avg_percent: avg,
                        subject,
                        work,
                    })
                })
                .collect::<AppResult<Vec<_>>>()?;
            Ok(LessonSummary { lesson, works })
        })
        .collect()
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ResultRow {
    pub activity: crate::activity::ActivitySummary,
    pub watch: crate::episodes::Watch,
    pub participant_id: String,
    /// Ученик из списка класса; None — имя введено вручную (открытый урок).
    pub student_id: Option<String>,
    pub name: String,
    pub status: AttemptStatus,
    pub answered: u32,
    pub score: Option<f64>,
    pub percent: Option<f64>,
    pub grade: Option<u8>,
    /// Есть развёрнутые ответы, которые ещё не оценены.
    pub pending_review: bool,
    /// Ответы, пришедшие после конца работы: учитель ещё не решил, засчитать ли.
    pub late_answers: u32,
    /// Вариант теста ученика; None — у теста один вариант.
    pub variant: Option<String>,
    /// Баллы за каждый вопрос в порядке варианта ученика.
    pub per_question: Vec<f64>,
    /// Максимум за каждый вопрос варианта ученика (у вариантов баллы могут различаться).
    pub per_question_max: Vec<f64>,
    /// Какие из этих вопросов ждут проверки учителем.
    pub per_question_pending: Vec<bool>,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct WorkResults {
    pub work: Work,
    pub subject: String,
    pub lesson: Lesson,
    pub rows: Vec<ResultRow>,
    /// Именной урок: ученики класса, которые не писали работу.
    pub absent: Vec<String>,
    /// Баллы за вопросы в исходном порядке — для заголовков таблицы.
    pub question_points: Vec<f64>,
}

pub fn work_results(journal: &Journal, work_id: &str) -> AppResult<WorkResults> {
    let work = journal.work(work_id)?.ok_or_else(|| AppError::new("Работа не найдена"))?;
    let lesson = journal.lesson(&work.lesson_id)?.ok_or_else(|| AppError::new("Урок не найден"))?;
    let doc = journal.work_doc(&work.id)?;
    let progress = journal.work_progress(&work)?;

    let mut rows = Vec::new();
    for attempt in journal.attempts(&work.id)? {
        let Some(p) = journal.participant(&attempt.participant_id)? else { continue };
        let report = attempt_report(journal, &work, &attempt, &p.name, true)?;
        let prog = progress.iter().find(|x| x.participant_id == p.id);
        let finished = attempt.status != AttemptStatus::InProgress;
        rows.push(ResultRow {
            activity: report.activity.clone(),
            watch: prog.map(|x| x.watch.clone()).unwrap_or_default(),
            participant_id: p.id.clone(),
            student_id: p.student_id.clone(),
            name: p.name.clone(),
            status: attempt.status,
            answered: prog.map_or(0, |x| x.answered),
            score: finished.then_some(report.score),
            percent: finished.then_some(report.percent),
            grade: finished.then_some(report.grade),
            pending_review: finished && report.pending_review,
            late_answers: prog.map_or(0, |x| x.late_answers),
            variant: report.variant.clone(),
            per_question: doc
                .variant_questions(attempt.variant.as_deref())
                .iter()
                .map(|q| report.questions.iter().find(|r| r.id == q.id).map_or(0.0, |r| r.earned))
                .collect(),
            per_question_pending: doc
                .variant_questions(attempt.variant.as_deref())
                .iter()
                .map(|q| report.questions.iter().any(|r| r.id == q.id && r.pending))
                .collect(),
            per_question_max: doc.variant_questions(attempt.variant.as_deref()).iter().map(|q| q.points).collect(),
        });
    }
    rows.sort_by_key(|r| sort_key(&r.name));

    // Именной урок: ученики класса, которые не открыли работу.
    let mut absent = Vec::new();
    if let (LessonMode::Named, Some(class_id)) = (lesson.mode, lesson.class_id.as_deref()) {
        for s in journal.students(class_id)? {
            // По строкам, а не по подключённым: сброшенный мог написать работу и не вернуться.
            if !rows.iter().any(|r| r.student_id.as_deref() == Some(&s.id)) {
                absent.push(s.name);
            }
        }
    }

    Ok(WorkResults {
        // Заголовки столбцов — по самому длинному варианту.
        question_points: crate::works::variant_ids(&doc)
            .iter()
            .map(|v| doc.variant_questions(v.as_deref()).iter().map(|q| q.points).collect::<Vec<f64>>())
            .max_by_key(|p| p.len())
            .unwrap_or_default(),
        work,
        subject: doc.subject.trim().to_owned(),
        lesson,
        rows,
        absent,
    })
}

// ── Журнал класса: ученики × работы, как в бумажном журнале ────────────────

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct JournalStudent {
    /// Ученик из списка класса; для открытых уроков — имя-идентификатор.
    pub id: String,
    pub name: String,
    /// Удалён из списка класса: строка есть, только если он писал работы.
    pub removed: bool,
}

/// Класс во вкладках журнала. Удалённый остаётся, пока в журнале есть его работы.
#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct JournalClass {
    pub id: String,
    pub name: String,
    pub removed: bool,
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct JournalColumn {
    pub work_id: String,
    pub started_at: u64,
    pub title: String,
    pub subject: String,
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct JournalCell {
    pub row_id: String,
    pub work_id: String,
    /// Попытка ученика в этой работе — для открытия разбора из клетки.
    pub participant_id: String,
    pub grade: Option<u8>,
    pub score: Option<f64>,
    pub percent: Option<f64>,
    pub status: AttemptStatus,
    pub pending_review: bool,
    /// Ответы после конца работы, по которым учитель не решил: оценка может измениться.
    pub late_answers: u32,
    pub variant: Option<String>,
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ClassJournal {
    /// «5А»; None — работы уроков без класса (открытые уроки).
    pub class_name: Option<String>,
    pub rows: Vec<JournalStudent>,
    /// Работы класса по порядку проведения.
    pub columns: Vec<JournalColumn>,
    pub cells: Vec<JournalCell>,
}

/// Классы журнала: сначала нынешние, потом удалённые с работами.
pub fn journal_classes(journal: &Journal) -> AppResult<Vec<JournalClass>> {
    let mut list: Vec<JournalClass> =
        journal.classes()?.into_iter().map(|c| JournalClass { id: c.id, name: c.name, removed: false }).collect();
    let conn = journal.conn();
    let mut stmt = conn.prepare(
        "SELECT id, name FROM classes c WHERE archived = 1
           AND EXISTS (SELECT 1 FROM lessons l JOIN works w ON w.lesson_id = l.id WHERE l.class_id = c.id)
         ORDER BY created_at",
    )?;
    let removed = stmt.query_map([], |r| Ok(JournalClass { id: r.get(0)?, name: r.get(1)?, removed: true }))?;
    for class in removed {
        list.push(class?);
    }
    Ok(list)
}

/// Строки журнала: список класса по алфавиту (и удалённые, у кого есть работы) или уникальные имена
/// открытых уроков.
fn journal_rows(journal: &Journal, class_id: Option<&str>, named: &[(String, String)], cells: &[JournalCell]) -> AppResult<Vec<JournalStudent>> {
    match class_id {
        Some(id) => {
            let conn = journal.conn();
            let mut stmt = conn.prepare("SELECT id, name, archived FROM students WHERE class_id = ?1")?;
            let mut rows = stmt
                .query_map([id], |r| Ok(JournalStudent { id: r.get(0)?, name: r.get(1)?, removed: r.get(2)? }))?
                .collect::<Result<Vec<_>, _>>()?;
            rows.retain(|s| !s.removed || cells.iter().any(|c| c.row_id == s.id));
            rows.sort_by_key(|s| sort_key(&s.name));
            Ok(rows)
        }
        None => {
            let mut seen: Vec<JournalStudent> = Vec::new();
            for (id, name) in named {
                if !seen.iter().any(|s| &s.id == id) {
                    seen.push(JournalStudent { id: id.clone(), name: name.clone(), removed: false });
                }
            }
            seen.sort_by_key(|s| sort_key(&s.name));
            Ok(seen)
        }
    }
}

/// Журнал класса: строки — ученики, колонки — все работы уроков этого класса
/// по порядку проведения, в клетках — итог попытки. Работы идутущих уроков тоже
/// видны (статус «в процессе»). `class_id` без значения — открытые уроки без класса.
pub fn class_journal(journal: &Journal, class_id: Option<&str>) -> AppResult<ClassJournal> {
    // Блокировка соединения — только на время запроса колонок: дальше
    // вызывается work_results, которая берёт её же.
    let work_ids: Vec<String> = {
        let conn = journal.conn();
        let mut stmt = conn.prepare(
            "SELECT w.id FROM works w
             JOIN lessons l ON l.id = w.lesson_id
             WHERE (?1 IS NULL AND l.class_id IS NULL) OR l.class_id = ?1
             ORDER BY w.started_at, w.id",
        )?;
        let rows = stmt
            .query_map(params![class_id], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        rows
    };

    let class_name = match class_id {
        Some(id) => journal_classes(journal)?.into_iter().find(|c| c.id == id).map(|c| if c.removed { format!("{} (удалён)", c.name) } else { c.name }),
        None => None,
    };

    let mut cells = Vec::new();
    let mut names: Vec<(String, String)> = Vec::new();
    let mut columns = Vec::with_capacity(work_ids.len());
    for work_id in work_ids {
        let results = work_results(journal, &work_id)?;
        let mut in_work: HashMap<String, u32> = HashMap::new();
        for row in &results.rows {
            let row_id = match (&row.student_id, class_id) {
                (Some(sid), Some(_)) => sid.clone(),
                _ => {
                    let id = format!("имя:{}", sort_key(&row.name));
                    // Два участника одной работы под одним на вид именем — две строки: иначе одна оценка пропадёт.
                    let n = in_work.entry(id.clone()).and_modify(|n| *n += 1).or_insert(1);
                    let id = if *n > 1 { format!("{id}#{n}") } else { id };
                    names.push((id.clone(), row.name.clone()));
                    id
                }
            };
            cells.push(JournalCell {
                row_id,
                work_id: work_id.clone(),
                participant_id: row.participant_id.clone(),
                grade: row.grade,
                score: row.score,
                percent: row.percent,
                status: row.status,
                pending_review: row.pending_review,
                late_answers: row.late_answers,
                variant: row.variant.clone(),
            });
        }
        columns.push(JournalColumn {
            work_id,
            started_at: results.work.started_at,
            title: results.work.title,
            subject: results.subject,
        });
    }
    let rows = journal_rows(journal, class_id, &names, &cells)?;
    Ok(ClassJournal { class_name, rows, columns, cells })
}

// ── Очистка журнала ─────────────────────────────────────────────────────────

impl Journal {
    /// Работы, запущенные из файла: (id работы, путь файла).
    pub fn work_ids_by_source(&self) -> AppResult<Vec<(String, String)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT id, source_path FROM works WHERE source_path IS NOT NULL")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Удалить работу со всеми попытками и ответами. Идущую работу удалить нельзя.
    pub fn delete_work(&self, work_id: &str) -> AppResult<()> {
        self.atomic(|| {
            if self.work(work_id)?.is_some_and(|w| w.ended_at.is_none()) {
                return Err(AppError::new("Работа ещё идёт — сначала завершите её"));
            }
            let tx = self.conn();
            tx.execute(
                "DELETE FROM answers WHERE attempt_id IN (SELECT id FROM attempts WHERE work_id = ?1)",
                [work_id],
            )?;
            tx.execute("DELETE FROM attempts WHERE work_id = ?1", [work_id])?;
            tx.execute("DELETE FROM works WHERE id = ?1", [work_id])?;
            *self.work_doc_cache.lock().unwrap_or_else(|e| e.into_inner()) = Default::default();
            Ok(())
        })
    }

    /// Удалить урок целиком: работы, ответы, подписавшихся. Идущий урок удалить нельзя.
    pub fn delete_lesson(&self, lesson_id: &str) -> AppResult<()> {
        self.atomic(|| {
            if self.active_lesson()?.is_some_and(|l| l.id == lesson_id) {
                return Err(AppError::new("Урок ещё идёт — сначала завершите его"));
            }
            let tx = self.conn();
            tx.execute(
                "DELETE FROM answers WHERE attempt_id IN
                   (SELECT a.id FROM attempts a JOIN works w ON w.id = a.work_id WHERE w.lesson_id = ?1)",
                [lesson_id],
            )?;
            tx.execute("DELETE FROM attempts WHERE work_id IN (SELECT id FROM works WHERE lesson_id = ?1)", [lesson_id])?;
            tx.execute("DELETE FROM works WHERE lesson_id = ?1", [lesson_id])?;
            tx.execute("DELETE FROM participants WHERE lesson_id = ?1", [lesson_id])?;
            tx.execute("DELETE FROM lessons WHERE id = ?1", [lesson_id])?;
            *self.work_doc_cache.lock().unwrap_or_else(|e| e.into_inner()) = Default::default();
            Ok(())
        })
    }

    /// Удалить завершённые уроки, начатые раньше `before` (все — если None). Возвращает число уроков.
    pub fn clear_history(&self, before: Option<u64>) -> AppResult<u32> {
        let ids: Vec<String> = self
            .conn()
            .prepare("SELECT id FROM lessons WHERE ended_at IS NOT NULL AND started_at < ?1")?
            .query_map([before.map_or(i64::MAX, |b| b as i64)], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        for id in &ids {
            self.delete_lesson(id)?;
        }
        // Освободить место на диске после массового удаления.
        if !ids.is_empty() {
            let _ = self.conn().execute_batch("VACUUM;");
        }
        Ok(ids.len() as u32)
    }
}

// ── Выгрузка в Excel ────────────────────────────────────────────────────────

const STATUS_TEXT: [(AttemptStatus, &str); 3] = [
    (AttemptStatus::InProgress, "не сдано"),
    (AttemptStatus::Submitted, "сдано"),
    (AttemptStatus::Closed, "время вышло"),
];

/// Подсказка по вопросу теста из журнала прошлых работ.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct QuestionHistory {
    pub question_id: String,
    /// В скольких работах был этот вопрос.
    pub works: u32,
    /// Сколько учеников ответили и сколько — верно (по всем работам).
    pub answered: u32,
    pub correct: u32,
    /// Развёрнутый ответ: средняя доля набранных баллов, 0…1. Верного ответа у него нет.
    pub avg_share: Option<f64>,
    pub last_at: u64,
    pub last_class: Option<String>,
    /// Вопрос в файле отличается от того, что был в последней работе.
    pub changed: bool,
}

/// По прошлым работам с этим файлом теста (путь сравнивается в каноническом виде).
pub fn question_history(journal: &Journal, path: &str, current: &TestDoc) -> AppResult<Vec<QuestionHistory>> {
    let wanted = crate::library::canonical(Path::new(path));
    let mut works: Vec<Work> = journal
        .work_ids_by_source()?
        .into_iter()
        .filter(|(_, src)| crate::library::canonical(Path::new(src)) == wanted)
        .filter_map(|(id, _)| journal.work(&id).ok().flatten())
        .collect();
    works.sort_by_key(|w| w.started_at);
    // В копии работы одинаковые картинки уже сведены к одному id.
    let mut current = current.clone();
    current.unify_images();

    let mut list: Vec<QuestionHistory> = Vec::new();
    for work in &works {
        let doc = journal.work_doc(&work.id)?;
        let class = journal.lesson(&work.lesson_id)?.and_then(|l| l.class_name);
        for stat in crate::reports::question_stats(journal, work)? {
            // Развёрнутый ответ до проверки ни верный, ни неверный.
            let answered = if stat.kind == "essay" { stat.reviewed } else { stat.answered };
            if answered == 0 {
                continue;
            }
            // Изменён ли вопрос с последней работы, где он был: сравнение без учёта баллов.
            let same = |q: &crate::test_file::Question| crate::test_file::Question { points: 0.0, ..q.clone() };
            let was = doc.questions.iter().find(|q| q.id == stat.id).map(same);
            let now = current.questions.iter().find(|q| q.id == stat.id).map(same);
            let changed = was.is_some() && now.is_some() && was != now;
            let share = stat.avg_score.filter(|_| stat.points > 0.0).map(|s| s / stat.points);
            match list.iter_mut().find(|h| h.question_id == stat.id) {
                Some(h) => {
                    h.avg_share = match (h.avg_share, share) {
                        (Some(a), Some(b)) => {
                            let (n, m) = (f64::from(h.answered), f64::from(answered));
                            Some((a * n + b * m) / (n + m))
                        }
                        _ => None,
                    };
                    h.works += 1;
                    h.answered += answered;
                    h.correct += stat.correct;
                    h.last_at = work.started_at;
                    h.last_class = class.clone();
                    h.changed = changed;
                }
                None => list.push(QuestionHistory {
                    question_id: stat.id,
                    works: 1,
                    answered,
                    correct: stat.correct,
                    avg_share: share,
                    last_at: work.started_at,
                    last_class: class.clone(),
                    changed,
                }),
            }
        }
    }
    // Вопросов, которых больше нет в файле, показывать некуда.
    list.retain(|h| current.questions.iter().any(|q| q.id == h.question_id));
    Ok(list)
}

fn status_text(s: AttemptStatus) -> &'static str {
    STATUS_TEXT.iter().find(|(x, _)| *x == s).map_or("", |(_, t)| t)
}

impl From<rust_xlsxwriter::XlsxError> for AppError {
    fn from(e: rust_xlsxwriter::XlsxError) -> Self {
        AppError::new(format!("Не удалось сохранить файл Excel: {e}"))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassExportWork {
    pub work_id: String,
    /// Смещение от местного времени к UTC для момента запуска работы (как в JavaScript).
    pub timezone_offset_minutes: i32,
}

/// Журнал класса: одна строка на ученика, одна колонка на видимую работу.
pub fn export_class_xlsx(
    journal: &Journal,
    class_id: Option<&str>,
    works: &[ClassExportWork],
    path: &Path,
) -> AppResult<()> {
    use rust_xlsxwriter::{ExcelDateTime, Format, FormatAlign, FormatBorder, Workbook};

    const FIRST_STUDENT_ROW: u32 = 5;
    const SECONDS_PER_DAY: i64 = 86_400;

    if works.is_empty() {
        return Err(AppError::new("Нет работ для выгрузки"));
    }
    if works.len() > 16_383 {
        return Err(AppError::new("Для всех работ не хватит столбцов Excel. Выберите один предмет."));
    }

    let matrix = class_journal(journal, class_id)?;
    let columns: HashMap<_, _> = matrix.columns.iter().map(|c| (c.work_id.as_str(), c)).collect();
    let cells: HashMap<_, _> = matrix.cells.iter().map(|c| ((c.row_id.as_str(), c.work_id.as_str()), c)).collect();
    let selected = works
        .iter()
        .map(|w| {
            let column = columns.get(w.work_id.as_str()).ok_or_else(|| AppError::new("Работа не найдена в этом классе"))?;
            let local_seconds = (column.started_at / 1_000) as i64 - i64::from(w.timezone_offset_minutes) * 60;
            Ok((*column, local_seconds))
        })
        .collect::<AppResult<Vec<_>>>()?;

    // Удалённый без оценок в выбранных работах — строка из одних прочерков, её нет и в окне.
    let rows: Vec<_> = matrix
        .rows
        .iter()
        .filter(|s| !s.removed || selected.iter().any(|(c, _)| cells.contains_key(&(s.id.as_str(), c.work_id.as_str()))))
        .collect();

    let title = Format::new().set_bold().set_font_size(15);
    let hint = Format::new().set_font_color(0x605d5d).set_align(FormatAlign::VerticalCenter);
    let grid = Format::new().set_border(FormatBorder::Thin).set_border_color(0xe1ded7).set_align(FormatAlign::VerticalCenter);
    let centered = grid.clone().set_align(FormatAlign::Center);
    let header = centered.clone().set_background_color(0xf7f5ef).set_text_wrap();
    let date_header = header.clone().set_background_color(0xebe6d9).set_bold().set_num_format("dd.mm.yyyy");
    let time_header = header.clone().set_font_color(0x605d5d).set_num_format("hh:mm");
    let work_header = header.clone().set_bold();
    let name = grid.clone().set_indent(1).set_text_wrap();
    let grade = centered.clone().set_bold();
    let provisional = grade.clone().set_italic().set_background_color(0xffefd0);
    let missing = centered.clone().set_font_color(0x686460);

    let mut workbook = Workbook::new();
    let sheet = workbook.add_worksheet().set_name("Журнал")?;
    let class = matrix.class_name.as_deref().unwrap_or("Без класса");
    sheet.write_string_with_format(0, 0, format!("Журнал · {class}"), &title)?;
    sheet.write_string_with_format(0, 1, "— не писал    … в процессе    Курсив — оценка может измениться: есть непроверенные или пришедшие после конца ответы", &hint)?;
    sheet.set_row_height(0, 24)?;
    sheet.set_screen_gridlines(false);
    sheet.set_column_width(0, 35)?;
    sheet.merge_range(1, 0, FIRST_STUDENT_ROW - 1, 0, "Ученик", &work_header)?;

    let mut col = 1u16;
    for group in selected.chunk_by(|a, b| a.1.div_euclid(SECONDS_PER_DAY) == b.1.div_euclid(SECONDS_PER_DAY)) {
        let last_col = col + group.len() as u16 - 1;
        if last_col > col {
            sheet.merge_range(1, col, 1, last_col, "", &date_header)?;
        }
        let day_start = group[0].1.div_euclid(SECONDS_PER_DAY) * SECONDS_PER_DAY;
        sheet.write_datetime_with_format(1, col, ExcelDateTime::from_timestamp(day_start)?, &date_header)?;
        for (work, local_seconds) in group {
            let time = local_seconds.rem_euclid(SECONDS_PER_DAY) as f64 / SECONDS_PER_DAY as f64;
            let subject = if work.subject.is_empty() { "Предмет не указан" } else { &work.subject };
            sheet.set_column_width(col, 25)?;
            sheet.write_number_with_format(2, col, time, &time_header)?;
            sheet.write_string_with_format(3, col, crate::xlsx_io::cell_part(&work.title), &work_header)?;
            sheet.write_string_with_format(4, col, subject, &header)?;

            for (i, student) in rows.iter().enumerate() {
                let row = FIRST_STUDENT_ROW + i as u32;
                match cells.get(&(student.id.as_str(), work.work_id.as_str())) {
                    None => sheet.write_string_with_format(row, col, "—", &missing)?,
                    Some(cell) if cell.status == AttemptStatus::InProgress => sheet.write_string_with_format(row, col, "…", &missing)?,
                    Some(cell) => {
                        let format = if cell.pending_review || cell.late_answers > 0 { &provisional } else { &grade };
                        if let Some(value) = cell.grade {
                            sheet.write_number_with_format(row, col, value, format)?
                        } else {
                            sheet.write_string_with_format(row, col, "·", format)?
                        }
                    }
                };
            }
            col += 1;
        }
    }
    for (i, student) in rows.iter().enumerate() {
        let label = if student.removed { format!("{} (удалён из класса)", student.name) } else { student.name.clone() };
        sheet.write_string_with_format(FIRST_STUDENT_ROW + i as u32, 0, label, &name)?;
    }
    sheet.set_freeze_panes(FIRST_STUDENT_ROW, 1)?;
    workbook.save(path)?;
    Ok(())
}

/// Результаты работы в Excel (.xlsx): лист «Результаты» и лист «По вопросам».
/// Минималистично: заголовок, закреплённая шапка с фильтром, числа — числами.
/// `started` — дата и время работы, подписанные окном программы по местному времени.
pub fn export_xlsx(journal: &Journal, work_id: &str, started: &str, path: &Path) -> AppResult<()> {
    use rust_xlsxwriter::{Color, Format, FormatAlign, FormatBorder, Workbook};

    let r = work_results(journal, work_id)?;
    let stats = crate::reports::question_stats(journal, &r.work)?;
    let class = r.lesson.class_name.clone().unwrap_or_else(|| "открытый урок".into());
    let subject = if r.subject.is_empty() { String::new() } else { format!(" · {}", r.subject) };

    let title = Format::new().set_bold().set_font_size(14);
    let sub = Format::new().set_font_color(Color::RGB(0x7d7979));
    let head = Format::new()
        .set_bold()
        .set_font_color(Color::RGB(0x605d5d))
        .set_border_bottom(FormatBorder::Thin)
        .set_border_bottom_color(Color::RGB(0x201f1d));
    let head_c = head.clone().set_align(FormatAlign::Center);
    let int = Format::new().set_num_format("0");
    let int_italic = int.clone().set_italic();
    let dec = Format::new().set_num_format("0.##");
    let dec_italic = Format::new().set_num_format("0.##").set_italic();
    let center = Format::new().set_align(FormatAlign::Center);
    let center_italic = center.clone().set_italic();
    let muted = Format::new().set_font_color(Color::RGB(0x9b9797)).set_italic();
    let warn = Format::new().set_font_color(Color::RGB(0x9a6d1f));

    let mut wb = Workbook::new();

    // ── Результаты ──
    let ws = wb.add_worksheet().set_name("Результаты")?;
    let qn = r.question_points.len() as u16;
    ws.write_string_with_format(0, 0, crate::xlsx_io::cell_part(&r.work.title), &title)?;
    ws.write_string_with_format(
        1,
        0,
        format!(
            "{started} · {class}{subject} · вопросов: {}, баллов: {}{}",
            r.work.question_count,
            num(r.work.max_score),
            match () {
                _ if r.rows.iter().any(|x| x.pending_review) => " · ? — ждёт проверки, итог курсивом предварительный",
                _ if r.rows.iter().any(|x| x.late_answers > 0) => " · итог курсивом предварительный: есть ответы после конца работы",
                _ => "",
            }
        ),
        &sub,
    )?;
    // Столбец «Вариант» — только если у теста несколько вариантов.
    let with_variant = r.rows.iter().any(|x| x.variant.is_some());
    let first_q: u16 = if with_variant { 7 } else { 6 };
    let mut headers = vec!["№", "Ученик", "Статус", "Баллы", "%", "Оценка"];
    if with_variant {
        headers.push("Вариант");
    }
    for (c, h) in headers.iter().enumerate() {
        let f = if c == 1 || c == 2 { &head } else { &head_c };
        ws.write_string_with_format(3, c as u16, *h, f)?;
    }
    for q in 0..qn {
        ws.write_string_with_format(3, first_q + q, format!("В{}", q + 1), &head_c)?;
    }

    let mut row = 4u32;
    for (i, x) in r.rows.iter().enumerate() {
        ws.write_number_with_format(row, 0, (i + 1) as f64, &int)?;
        ws.write_string(row, 1, &x.name)?;
        let st = if x.pending_review { "не проверено" } else { status_text(x.status) };
        let late = if x.late_answers > 0 { format!("{st} · после конца: {}", x.late_answers) } else { st.to_string() };
        let st = late.as_str();
        match x.status {
            _ if x.pending_review || x.late_answers > 0 => ws.write_string_with_format(row, 2, st, &warn)?,
            AttemptStatus::Closed => ws.write_string_with_format(row, 2, st, &warn)?,
            AttemptStatus::InProgress => ws.write_string_with_format(row, 2, st, &muted)?,
            AttemptStatus::Submitted => ws.write_string(row, 2, st)?,
        };
        // Пока не проверено — итог предварительный: курсивом.
        let provisional = x.pending_review || x.late_answers > 0;
        if let Some(score) = x.score {
            ws.write_number_with_format(row, 3, score, if provisional { &dec_italic } else { &dec })?;
        }
        if let Some(p) = x.percent {
            ws.write_number_with_format(row, 4, p.round(), if provisional { &int_italic } else { &int })?;
        }
        if let Some(g) = x.grade {
            ws.write_number_with_format(row, 5, f64::from(g), if provisional { &center_italic } else { &center })?;
        }
        if let Some(v) = &x.variant {
            ws.write_string_with_format(row, 6, v, &center)?;
        }
        if x.status != AttemptStatus::InProgress {
            for (q, v) in x.per_question.iter().enumerate() {
                if x.per_question_pending[q] {
                    ws.write_string_with_format(row, first_q + q as u16, "?", &center_italic)?;
                } else {
                    ws.write_number_with_format(row, first_q + q as u16, *v, &dec)?;
                }
            }
        }
        row += 1;
    }
    for name in &r.absent {
        ws.write_string(row, 1, name)?;
        ws.write_string_with_format(row, 2, "не писал", &muted)?;
        row += 1;
    }

    ws.set_column_width(0, 5)?;
    ws.set_column_width(1, 30)?;
    ws.set_column_width(2, if r.rows.iter().any(|x| x.late_answers > 0) { 30 } else { 14 })?;
    ws.set_column_width(3, 8)?;
    ws.set_column_width(4, 7)?;
    ws.set_column_width(5, 8)?;
    for q in 0..qn {
        ws.set_column_width(first_q + q, 5)?;
    }
    ws.set_freeze_panes(4, 2)?;
    if row > 4 {
        ws.autofilter(3, 0, row - 1, first_q + qn - 1)?;
    }

    // ── По вопросам ──
    let ws = wb.add_worksheet().set_name("По вопросам")?;
    ws.write_string_with_format(0, 0, crate::xlsx_io::cell_part(&r.work.title), &title)?;
    let essays = stats.iter().any(|q| q.kind == "essay");
    let note = if essays { ". У развёрнутых «верно» — полный балл, процент — от проверенных" } else { "" };
    ws.write_string_with_format(1, 0, format!("Сколько учеников ответили на вопрос верно{note}"), &sub)?;
    let mut heads = vec!["№", "Вопрос", "Баллы", "Ответили", "Верно", "% верно"];
    if essays {
        heads.extend(["Проверено", "Средний балл"]);
    }
    for (c, h) in heads.iter().enumerate() {
        ws.write_string_with_format(3, c as u16, *h, if c == 1 { &head } else { &head_c })?;
    }
    for (i, q) in stats.iter().enumerate() {
        let row = 4 + i as u32;
        ws.write_number_with_format(row, 0, f64::from(q.number), &int)?;
        ws.write_string(row, 1, if q.text.trim().is_empty() { "(картинка)".to_string() } else { crate::xlsx_io::cell_part(&q.text) })?;
        ws.write_number_with_format(row, 2, q.points, &dec)?;
        ws.write_number_with_format(row, 3, f64::from(q.answered), &int)?;
        let essay = q.kind == "essay";
        let checked = if essay { q.reviewed } else { q.answered };
        if !essay || checked > 0 {
            ws.write_number_with_format(row, 4, f64::from(q.correct), &int)?;
        }
        if checked > 0 {
            ws.write_number_with_format(row, 5, (100.0 * f64::from(q.correct) / f64::from(checked)).round(), &int)?;
        }
        if essay {
            ws.write_number_with_format(row, 6, f64::from(q.reviewed), &int)?;
            if let Some(avg) = q.avg_score {
                ws.write_number_with_format(row, 7, avg, &dec)?;
            }
        }
    }
    ws.set_column_width(0, 5)?;
    ws.set_column_width(1, 60)?;
    for c in 2..heads.len() as u16 {
        ws.set_column_width(c, 11)?;
    }
    ws.set_freeze_panes(4, 0)?;

    wb.save(path)?;
    Ok(())
}

pub(crate) fn num(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{}", v as i64)
    } else {
        format!("{v:.1}").replace('.', ",")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lessons::JoinRequest;
    use crate::works::tests::sample_doc;
    use crate::works::WorkSettings;

    #[test]
    fn overview_results_and_csv() {
        let j = Journal::in_memory().unwrap();
        let c = j.create_class("5А", 1).unwrap();
        let st = j
            .add_students(&c.id, &["Петрова Анна".into(), "Иванов Иван".into(), "Сидоров; Олег".into()], 1)
            .unwrap()
            .added;
        let l = j.start_lesson(LessonMode::Named, Some(&c.id), None, 1).unwrap();
        let join = |sid: &str| {
            j.join_lesson(&JoinRequest { lesson_id: l.id.clone(), student_id: Some(sid.into()), name: None, code: Some(l.join_code.clone()) }, 2)
                .unwrap()
                .participant
                .id
        };
        let petrova = join(&st[0].id);
        let ivanov = join(&st[1].id);
        let w = j.start_work(&l.id, &sample_doc(), None, &WorkSettings::default(), None, 10).unwrap();

        let a = j.open_attempt(&w, &petrova, 11).unwrap();
        j.save_answer(&w, &a, "q1", &crate::works::tests::pick(&["a"]), 12).unwrap();
        j.save_answer(&w, &a, "q2", &crate::works::tests::pick(&["d", "f"]), 12).unwrap();
        j.submit_attempt(&w, &a, 13).unwrap();
        j.open_attempt(&w, &ivanov, 11).unwrap(); // открыл и не сдал
        j.end_work(&w.id, 20).unwrap();

        let ov = overview(&j).unwrap();
        assert_eq!(ov.len(), 1);
        assert_eq!((ov[0].works[0].participants, ov[0].works[0].finished), (2, 2));
        // Петрова 100%, Иванов 0% (закрыт без ответов) → среднее 50%.
        assert_eq!(ov[0].works[0].avg_percent, Some(50.0));

        let r = work_results(&j, &w.id).unwrap();
        let names: Vec<_> = r.rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["Иванов Иван", "Петрова Анна"]);
        assert_eq!(r.rows[1].per_question, [1.0, 2.0]);
        assert_eq!(r.rows[1].grade, Some(5));
        assert_eq!(r.rows[0].status, AttemptStatus::Closed);
        assert_eq!(r.absent, ["Сидоров; Олег"]);

        // Excel: настоящий .xlsx с двумя листами, имена и числа на месте.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Дроби.xlsx");
        export_xlsx(&j, &w.id, "12.10.2026 14:05", &path).unwrap();
        let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
        let mut read = |name: &str| {
            let mut s = String::new();
            std::io::Read::read_to_string(&mut zip.by_name(name).unwrap(), &mut s).unwrap();
            s
        };
        let wb = read("xl/workbook.xml");
        assert!(wb.contains("Результаты") && wb.contains("По вопросам"));
        let strings = read("xl/sharedStrings.xml");
        for s in ["Иванов Иван", "Петрова Анна", "Сидоров; Олег", "не писал", "время вышло", "12.10.2026 14:05"] {
            assert!(strings.contains(s), "нет «{s}» в файле");
        }
        let sheet = read("xl/worksheets/sheet1.xml");
        assert!(sheet.contains("<pane"), "шапка закреплена");
        assert!(sheet.contains("<autoFilter"), "есть фильтр");
    }

    /// Непроверенные развёрнутые не занижают средний и не считаются ошибкой.
    #[test]
    fn unreviewed_essays_do_not_lower_results() {
        use crate::answer::Answer;
        use calamine::{DataType, Reader};
        let j = Journal::in_memory().unwrap();
        let mut doc = sample_doc();
        doc.questions.truncate(2);
        let e = &mut doc.questions[1];
        (e.kind, e.options, e.points) = ("essay".into(), Vec::new(), 4.0);
        let l = j.start_lesson(LessonMode::Open, None, None, 1).unwrap();
        let w = j.start_work(&l.id, &doc, None, &WorkSettings::default(), None, 10).unwrap();
        let mut attempts = Vec::new();
        for name in ["Белов Ян", "Иванов Иван", "Петров Пётр"] {
            let req = JoinRequest { lesson_id: l.id.clone(), student_id: None, name: Some(name.into()), code: Some(l.join_code.clone()) };
            let p = j.join_lesson(&req, 11).unwrap().participant;
            let a = j.open_attempt(&w, &p.id, 12).unwrap();
            j.save_answer(&w, &a, "q1", &crate::works::tests::pick(&["a"]), 13).unwrap();
            j.save_answer(&w, &a, "q2", &Answer::Text("Ответ".into()), 13).unwrap();
            j.submit_attempt(&w, &a, 14).unwrap();
            attempts.push(a);
        }
        let avg = || overview(&j).unwrap().remove(0).works.remove(0).avg_percent;
        assert_eq!(avg(), None, "ни одна работа не проверена");
        j.review_answer(&w, &attempts[0], "q2", Some(4.0), None, 20).unwrap();
        j.review_answer(&w, &attempts[1], "q2", Some(1.5), None, 20).unwrap();
        assert_eq!(avg(), Some((100.0 + 50.0) / 2.0));

        let r = work_results(&j, &w.id).unwrap();
        assert_eq!(r.rows.iter().map(|x| x.per_question_pending.clone()).collect::<Vec<_>>(), [[false, false], [false, false], [false, true]]);
        // Часть баллов — не «верно» и в разборе, и в сводке.
        let correct = |i: usize| {
            let a = j.attempt(&w.id, &attempts[i].participant_id).unwrap().unwrap();
            let r = attempt_report(&j, &w, &a, "", true).unwrap();
            let q = r.questions.iter().find(|q| q.id == "q2").unwrap();
            (q.is_correct, q.earned, q.pending)
        };
        assert_eq!([correct(0), correct(1), correct(2)], [(true, 4.0, false), (false, 1.5, false), (false, 0.0, true)]);
        let s = crate::reports::question_stats(&j, &w).unwrap().remove(1);
        assert_eq!((s.answered, s.reviewed, s.correct, s.avg_score), (3, 2, 1, Some(2.75)));

        // Ученик ещё пишет: проверять нечего, хотя ответ уже есть.
        let req = JoinRequest { lesson_id: l.id.clone(), student_id: None, name: Some("Яшин Лев".into()), code: Some(l.join_code.clone()) };
        let p = j.join_lesson(&req, 30).unwrap().participant;
        let a = j.open_attempt(&w, &p.id, 31).unwrap();
        j.save_answer(&w, &a, "q2", &Answer::Text("Пишу".into()), 32).unwrap();
        assert_eq!(crate::reports::question_stats(&j, &w).unwrap()[1].waiting, 1);
        assert_eq!(overview(&j).unwrap()[0].works[0].pending, 1);

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Работа.xlsx");
        export_xlsx(&j, &w.id, "сегодня", &path).unwrap();
        let mut wb: calamine::Xlsx<_> = calamine::open_workbook(&path).unwrap();
        let results = wb.worksheet_range("Результаты").unwrap();
        assert_eq!(results[(6, 7)].get_string(), Some("?"));
        assert_eq!(results[(5, 7)].get_float(), Some(1.5));
        let by_question = wb.worksheet_range("По вопросам").unwrap();
        assert_eq!([4, 5, 6, 7].map(|c| by_question[(5, c)].get_float()), [Some(1.0), Some(50.0), Some(2.0), Some(2.75)]);
    }

    #[test]
    fn deleting_history() {
        let j = Journal::in_memory().unwrap();
        // Старый урок с работой и ответом.
        let old = j.start_lesson(LessonMode::Open, None, None, 1_000).unwrap();
        let p = j
            .join_lesson(&JoinRequest { lesson_id: old.id.clone(), student_id: None, name: Some("Иванов Иван".into()), code: Some(old.join_code.clone()) }, 1_000)
            .unwrap()
            .participant;
        let w = j.start_work(&old.id, &sample_doc(), None, &WorkSettings::default(), None, 1_100).unwrap();
        let a = j.open_attempt(&w, &p.id, 1_200).unwrap();
        j.save_answer(&w, &a, "q1", &crate::works::tests::pick(&["a"]), 1_300).unwrap();
        j.end_work(&w.id, 1_400).unwrap();
        j.end_lesson(&old.id, 1_500).unwrap();
        // Новый, идущий урок с идущей работой.
        let cur = j.start_lesson(LessonMode::Open, None, None, 50_000).unwrap();
        let running = j.start_work(&cur.id, &sample_doc(), None, &WorkSettings::default(), None, 50_100).unwrap();

        assert!(j.delete_work(&running.id).is_err(), "идущую работу удалить нельзя");
        assert!(j.delete_lesson(&cur.id).is_err(), "идущий урок удалить нельзя");

        // «Старше 10 000» — только старый урок; идущий не трогаем никогда.
        assert_eq!(j.clear_history(Some(10_000)).unwrap(), 1);
        assert!(j.work(&w.id).unwrap().is_none());
        let rows: i64 = j.conn().query_row("SELECT COUNT(*) FROM answers", [], |r| r.get(0)).unwrap();
        assert_eq!(rows, 0);
        assert_eq!(j.clear_history(None).unwrap(), 0);
        assert_eq!(j.active_works().unwrap().len(), 1);
    }

    #[test]
    fn number_format() {
        assert_eq!(num(2.0), "2");
        assert_eq!(num(1.5), "1,5");
    }

    #[test]
    fn question_history_sums_works_and_marks_changed() {
        use crate::works::tests::{pick, sample_doc};
        use crate::works::WorkSettings;
        let j = Journal::in_memory().unwrap();
        let l = j.start_lesson(LessonMode::Open, None, None, 1).unwrap();
        let mut doc = sample_doc();
        for n in 0..2u64 {
            let p = j
                .join_lesson(
                    &crate::lessons::JoinRequest {
                        lesson_id: l.id.clone(),
                        student_id: None,
                        name: Some(format!("Ученик {n}")),
                        code: Some(l.join_code.clone()),
                    },
                    2,
                )
                .unwrap()
                .participant;
            let w = j
                .start_work(&l.id, &doc, Some("/tests/a.test"), &WorkSettings::default(), None, 10 + n)
                .unwrap();
            let a = j.open_attempt(&w, &p.id, 11).unwrap();
            // Первая работа: q1 верно; вторая: q1 неверно.
            j.save_answer(&w, &a, "q1", &pick(if n == 0 { &["a"] } else { &["b"] }), 12).unwrap();
            j.submit_attempt(&w, &a, 13).unwrap();
            j.end_work(&w.id, 14).unwrap();
        }
        let h = question_history(&j, "/tests/a.test", &doc).unwrap();
        let q1 = h.iter().find(|x| x.question_id == "q1").unwrap();
        assert_eq!((q1.works, q1.answered, q1.correct, q1.changed), (2, 2, 1, false));
        assert!(question_history(&j, "/tests/other.test", &doc).unwrap().is_empty());

        doc.questions[0].text = "Другой текст".into();
        let h = question_history(&j, "/tests/a.test", &doc).unwrap();
        assert!(h.iter().find(|x| x.question_id == "q1").unwrap().changed);
    }

    #[test]
    fn class_journal_matrix() {
        use calamine::{Data, DataType, Reader};

        let j = Journal::in_memory().unwrap();
        let c = j.create_class("5А", 1).unwrap();
        let st = j
            .add_students(&c.id, &["Петрова Анна".into(), "Иванов Иван".into(), "Сидоров Олег".into()], 1)
            .unwrap()
            .added;
        let l = j.start_lesson(LessonMode::Named, Some(&c.id), None, 10).unwrap();
        let join = |sid: &str| {
            j.join_lesson(&JoinRequest { lesson_id: l.id.clone(), student_id: Some(sid.into()), name: None, code: Some(l.join_code.clone()) }, 11)
                .unwrap()
                .participant
                .id
        };
        let petrova = join(&st[0].id);
        // Первая работа: написана и завершена.
        let mut doc = sample_doc();
        doc.subject = " Математика ".into();
        doc.title = "Дроби".into();
        let w1 = j.start_work(&l.id, &doc, None, &WorkSettings::default(), None, 100).unwrap();
        let a1 = j.open_attempt(&w1, &petrova, 120).unwrap();
        j.save_answer(&w1, &a1, "q1", &crate::works::tests::pick(&["a"]), 121).unwrap();
        j.save_answer(&w1, &a1, "q2", &crate::works::tests::pick(&["d", "f"]), 122).unwrap();
        j.submit_attempt(&w1, &a1, 123).unwrap();
        j.end_work(&w1.id, 125).unwrap();
        // Вторая работа: начата и не сдана.
        doc.subject = "Физика".into();
        doc.title = "Давление".into();
        let w2 = j.start_work(&l.id, &doc, None, &WorkSettings::default(), None, 60_130).unwrap();
        j.open_attempt(&w2, &petrova, 60_140).unwrap();

        let m = class_journal(&j, Some(&c.id)).unwrap();
        assert_eq!(m.class_name.as_deref(), Some("5А"));
        // Строки — весь класс по алфавиту, включая не писавших.
        let row_names: Vec<_> = m.rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(row_names, ["Иванов Иван", "Петрова Анна", "Сидоров Олег"]);
        // Колонки — работы по порядку проведения.
        assert_eq!(m.columns.iter().map(|c| c.work_id.as_str()).collect::<Vec<_>>(), [w1.id.as_str(), w2.id.as_str()]);
        assert_eq!(m.columns.iter().map(|c| c.subject.as_str()).collect::<Vec<_>>(), ["Математика", "Физика"]);
        assert_eq!(overview(&j).unwrap()[0].works[0].subject, "Математика");
        let cell = |row: &str, work: &str| m.cells.iter().find(|c| c.row_id == row && c.work_id == work);
        let petrova_id = &st[0].id;
        let first = cell(petrova_id, &w1.id).unwrap();
        assert_eq!((first.grade, first.status), (Some(5), AttemptStatus::Submitted));
        // Вторую работу Петрова открыла и не сдала — клетка «в процессе».
        assert_eq!(cell(petrova_id, &w2.id).unwrap().status, AttemptStatus::InProgress);
        // Иванов и Сидоров в работы не попали — клеток у них нет.
        assert!(m.cells.iter().all(|c| c.row_id != st[1].id && c.row_id != st[2].id));
        // Чужой класс — пусто.
        let other = j.create_class("6Б", 2).unwrap();
        assert!(class_journal(&j, Some(&other.id)).unwrap().columns.is_empty());

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Журнал.xlsx");
        let works = [
            ClassExportWork { work_id: w1.id, timezone_offset_minutes: -180 },
            ClassExportWork { work_id: w2.id, timezone_offset_minutes: -180 },
        ];
        assert!(export_class_xlsx(&j, Some(&other.id), &works, &path).is_err());
        assert!(!path.exists());
        let read_export = |works: &[ClassExportWork]| {
            export_class_xlsx(&j, Some(&c.id), works, &path).unwrap();
            let mut workbook: calamine::Xlsx<_> = calamine::open_workbook(&path).unwrap();
            (
                workbook.worksheet_range("Журнал").unwrap(),
                workbook.merge_cells_by_sheet_name("Журнал").unwrap(),
            )
        };
        let (all, merged) = read_export(&works);
        assert_eq!(all.get_size(), (8, 3));
        assert!(merged.iter().any(|d| d.start == (1, 1) && d.end == (1, 2)));
        assert!(matches!(all[(1, 1)], Data::DateTime(_)));
        assert!(matches!(all[(2, 1)], Data::DateTime(time) if time.as_f64() == 0.125));
        assert_eq!(all[(3, 1)].get_string(), Some("Дроби"));
        assert_eq!(all[(3, 2)].get_string(), Some("Давление"));
        assert_eq!(all[(4, 2)].get_string(), Some("Физика"));
        for (i, name) in row_names.iter().enumerate() {
            assert_eq!(all[(5 + i, 0)].get_string(), Some(*name));
        }
        assert_eq!(all[(5, 1)].get_string(), Some("—"));
        assert_eq!(all[(6, 1)].as_f64(), Some(5.0));
        assert_eq!(all[(6, 2)].get_string(), Some("…"));

        let (math, merged) = read_export(&works[..1]);
        assert_eq!(math.get_size(), (8, 2));
        assert_eq!(merged.len(), 1);
        assert_eq!(math[(3, 1)].get_string(), Some("Дроби"));
        assert_eq!(math[(4, 1)].get_string(), Some("Математика"));
        assert_eq!(math[(6, 0)].get_string(), Some("Петрова Анна"));
        assert_eq!(math[(6, 1)].as_f64(), Some(5.0));
    }

    #[test]
    fn class_journal_without_class_groups_open_lessons() {
        let j = Journal::in_memory().unwrap();
        let l1 = j.start_lesson(LessonMode::Open, None, None, 1_000).unwrap();
        let join = |l: &crate::lessons::Lesson, name: &str| {
            j.join_lesson(&JoinRequest { lesson_id: l.id.clone(), student_id: None, name: Some(name.into()), code: Some(l.join_code.clone()) }, 10)
                .unwrap()
                .participant
        };
        let p1 = join(&l1, "Федоров Гриша");
        let w1 = j.start_work(&l1.id, &sample_doc(), None, &WorkSettings::default(), None, 100).unwrap();
        let a = j.open_attempt(&w1, &p1.id, 110).unwrap();
        j.submit_attempt(&w1, &a, 120).unwrap();
        // Первый урок завершаем, чтобы можно было начать второй.
        j.end_lesson(&l1.id, 1_500).unwrap();
        let l2 = j.start_lesson(LessonMode::Open, None, None, 2_000).unwrap();
        let p2 = join(&l2, "федоров гриша"); // то же имя в другом регистре — одна строка
        let w2 = j.start_work(&l2.id, &sample_doc(), None, &WorkSettings::default(), None, 200).unwrap();
        j.open_attempt(&w2, &p2.id, 210).unwrap();

        let m = class_journal(&j, None).unwrap();
        assert!(m.class_name.is_none());
        assert_eq!(m.rows.len(), 1, "одно имя — одна строка");
        assert_eq!(m.columns.len(), 2);
        let row_id = &m.rows[0].id;
        assert_eq!(m.cells.iter().filter(|c| c.row_id == *row_id).count(), 2, "обе работы в строке");
    }

    #[test]
    fn removed_pupils_and_classes_keep_their_grades() {
        use calamine::{DataType, Reader};
        let j = Journal::in_memory().unwrap();
        let c = j.create_class("5А", 1).unwrap();
        let st = j.add_students(&c.id, &["Белова Анна".into(), "Иванов Иван".into(), "Сидоров Олег".into()], 1).unwrap().added;
        let empty = j.create_class("9Я", 1).unwrap();
        let l = j.start_lesson(LessonMode::Named, Some(&c.id), None, 10).unwrap();
        let req = JoinRequest { lesson_id: l.id.clone(), student_id: Some(st[1].id.clone()), name: None, code: Some(l.join_code.clone()) };
        let p = j.join_lesson(&req, 11).unwrap().participant;
        let w = j.start_work(&l.id, &sample_doc(), None, &WorkSettings::default(), None, 100).unwrap();
        let a = j.open_attempt(&w, &p.id, 120).unwrap();
        j.submit_attempt(&w, &a, 123).unwrap();
        j.end_lesson(&l.id, 130).unwrap();
        // Писавший остаётся с пометкой, не писавший — уходит.
        j.delete_student(&st[1].id).unwrap();
        j.delete_student(&st[2].id).unwrap();
        let rows = || {
            let m = class_journal(&j, Some(&c.id)).unwrap();
            m.rows.into_iter().map(|r| (r.name, r.removed)).collect::<Vec<_>>()
        };
        let expected = [("Белова Анна".to_string(), false), ("Иванов Иван".to_string(), true)];
        assert_eq!(rows(), expected);
        // Новый ученик с тем же именем — отдельная строка.
        j.add_students(&c.id, &["Иванов Иван".into()], 200).unwrap();
        assert_eq!(rows().len(), 3);
        // Удалённый класс с работами виден, без работ — нет; новый с тем же названием — рядом.
        j.delete_class(&c.id).unwrap();
        j.delete_class(&empty.id).unwrap();
        assert!(j.start_lesson(LessonMode::Named, Some(&c.id), None, 300).is_err());
        j.create_class("5А", 300).unwrap();
        let classes: Vec<_> = journal_classes(&j).unwrap().into_iter().map(|c| (c.name, c.removed)).collect();
        assert_eq!(classes, [("5А".to_string(), false), ("5А".to_string(), true)]);
        assert_eq!(rows().len(), 3);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Журнал.xlsx");
        export_class_xlsx(&j, Some(&c.id), &[ClassExportWork { work_id: w.id, timezone_offset_minutes: 0 }], &path).unwrap();
        let sheet = calamine::open_workbook::<calamine::Xlsx<_>, _>(&path).unwrap().worksheet_range("Журнал").unwrap();
        assert_eq!(sheet[(0, 0)].get_string(), Some("Журнал · 5А (удалён)"));
        assert!((5..8).any(|r| sheet[(r, 0)].get_string() == Some("Иванов Иван (удалён из класса)") && sheet[(r, 1)].get_float().is_some()));
    }

    /// В старом журнале в одной работе бывают двое с неотличимыми именами: обе оценки видны.
    #[test]
    fn two_pupils_with_look_alike_names_keep_their_rows() {
        let j = Journal::in_memory().unwrap();
        let l = j.start_lesson(LessonMode::Open, None, None, 1_000).unwrap();
        let w = j.start_work(&l.id, &sample_doc(), None, &WorkSettings::default(), None, 100).unwrap();
        for name in ["Петров Пётр", "Иванов Иван"] {
            let req = JoinRequest { lesson_id: l.id.clone(), student_id: None, name: Some(name.into()), code: Some(l.join_code.clone()) };
            let p = j.join_lesson(&req, 10).unwrap().participant;
            j.open_attempt(&w, &p.id, 110).unwrap();
        }
        j.conn().execute("UPDATE participants SET name = 'Иванoв Иван' WHERE name LIKE 'Петров%'", []).unwrap();
        let m = class_journal(&j, None).unwrap();
        assert_eq!((m.rows.len(), m.cells.len()), (2, 2));
        assert!(m.rows.iter().all(|r| m.cells.iter().filter(|c| c.row_id == r.id).count() == 1));
    }
}
