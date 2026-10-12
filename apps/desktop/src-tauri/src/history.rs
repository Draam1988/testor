//! Журнал проведённых работ: уроки, итоги работ, таблица результатов, выгрузка в CSV.

use crate::error::{AppError, AppResult};
use crate::journal::{sort_key, Journal};
use crate::lessons::{Lesson, LessonMode};
use crate::reports::attempt_report;
use crate::works::{percent, AttemptStatus, Work};
use serde::Serialize;
use std::path::Path;

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct WorkSummary {
    pub work: Work,
    /// Сколько учеников открыли работу.
    pub participants: u32,
    /// Сколько сдали или были закрыты по времени.
    pub finished: u32,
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
        .lessons_with_works(500)?
        .into_iter()
        .map(|lesson| {
            let works = journal
                .lesson_works(&lesson.id)?
                .into_iter()
                .map(|work| {
                    let progress = journal.work_progress(&work)?;
                    let scores: Vec<f64> = progress.iter().filter_map(|p| p.score).collect();
                    let avg = (!scores.is_empty())
                        .then(|| scores.iter().map(|s| percent(*s, work.max_score)).sum::<f64>() / scores.len() as f64);
                    Ok(WorkSummary {
                        participants: progress.len() as u32,
                        finished: progress.iter().filter(|p| p.status != AttemptStatus::InProgress).count() as u32,
                        avg_percent: avg,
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
    pub participant_id: String,
    pub name: String,
    pub status: AttemptStatus,
    pub answered: u32,
    pub score: Option<f64>,
    pub percent: Option<f64>,
    pub grade: Option<u8>,
    /// Баллы за каждый вопрос в порядке исходного теста.
    pub per_question: Vec<f64>,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct WorkResults {
    pub work: Work,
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
            participant_id: p.id.clone(),
            name: p.name.clone(),
            status: attempt.status,
            answered: prog.map_or(0, |x| x.answered),
            score: finished.then_some(report.score),
            percent: finished.then_some(report.percent),
            grade: finished.then_some(report.grade),
            per_question: doc
                .questions
                .iter()
                .map(|q| report.questions.iter().find(|r| r.id == q.id).map_or(0.0, |r| r.earned))
                .collect(),
        });
    }
    rows.sort_by_key(|r| sort_key(&r.name));

    // Именной урок: ученики класса, которые не открыли работу.
    let mut absent = Vec::new();
    if let (LessonMode::Named, Some(class_id)) = (lesson.mode, lesson.class_id.as_deref()) {
        let participants = journal.participants(&lesson.id)?;
        for s in journal.students(class_id)? {
            let wrote = participants
                .iter()
                .filter(|p| p.student_id.as_deref() == Some(&s.id))
                .any(|p| rows.iter().any(|r| r.participant_id == p.id));
            if !wrote {
                absent.push(s.name);
            }
        }
    }

    Ok(WorkResults {
        question_points: doc.questions.iter().map(|q| q.points).collect(),
        work,
        lesson,
        rows,
        absent,
    })
}

const STATUS_TEXT: [(AttemptStatus, &str); 3] = [
    (AttemptStatus::InProgress, "не сдал"),
    (AttemptStatus::Submitted, "сдал"),
    (AttemptStatus::Closed, "время вышло"),
];

fn num(v: f64) -> String {
    // Excel с русской локалью ждёт запятую в дробях.
    if v.fract() == 0.0 {
        format!("{}", v as i64)
    } else {
        format!("{v:.1}").replace('.', ",")
    }
}

fn cell(s: &str) -> String {
    if s.contains([';', '"', '\n']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// Таблица результатов в CSV для Excel: UTF-8 с BOM, разделитель «;».
pub fn results_csv(r: &WorkResults) -> String {
    let mut out = String::from("\u{feff}");
    let mut header = vec!["№".to_string(), "Ученик".into(), "Статус".into(), "Баллы".into(), "Из".into(), "%".into(), "Оценка".into()];
    header.extend((1..=r.question_points.len()).map(|i| format!("В{i}")));
    out.push_str(&header.join(";"));
    out.push_str("\r\n");

    for (i, row) in r.rows.iter().enumerate() {
        let status = STATUS_TEXT.iter().find(|(s, _)| *s == row.status).map_or("", |(_, t)| t);
        let mut cells = vec![
            (i + 1).to_string(),
            cell(&row.name),
            status.to_string(),
            row.score.map(num).unwrap_or_default(),
            num(r.work.max_score),
            row.percent.map(|p| format!("{}", p.round() as i64)).unwrap_or_default(),
            row.grade.map(|g| g.to_string()).unwrap_or_default(),
        ];
        cells.extend(row.per_question.iter().map(|v| num(*v)));
        out.push_str(&cells.join(";"));
        out.push_str("\r\n");
    }
    for name in &r.absent {
        out.push_str(&format!(";{};не писал\r\n", cell(name)));
    }
    out
}

pub fn export_csv(journal: &Journal, work_id: &str, path: &Path) -> AppResult<()> {
    let results = work_results(journal, work_id)?;
    std::fs::write(path, results_csv(&results))?;
    Ok(())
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
        let l = j.start_lesson(LessonMode::Named, Some(&c.id), 1).unwrap();
        let join = |sid: &str| {
            j.join_lesson(&JoinRequest { lesson_id: l.id.clone(), student_id: Some(sid.into()), name: None }, 2)
                .unwrap()
                .participant
                .id
        };
        let petrova = join(&st[0].id);
        let ivanov = join(&st[1].id);
        let w = j.start_work(&l.id, &sample_doc(), None, &WorkSettings::default(), 10).unwrap();

        let a = j.open_attempt(&w, &petrova, 11).unwrap();
        j.save_answer(&w, &a, "q1", &["a".into()], 12).unwrap();
        j.save_answer(&w, &a, "q2", &["d".into(), "f".into()], 12).unwrap();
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

        let csv = results_csv(&r);
        assert!(csv.starts_with('\u{feff}'));
        let lines: Vec<&str> = csv.trim_start_matches('\u{feff}').split("\r\n").collect();
        assert_eq!(lines[0], "№;Ученик;Статус;Баллы;Из;%;Оценка;В1;В2");
        assert_eq!(lines[1], "1;Иванов Иван;время вышло;0;3;0;2;0;0");
        assert_eq!(lines[2], "2;Петрова Анна;сдал;3;3;100;5;1;2");
        assert_eq!(lines[3], ";\"Сидоров; Олег\";не писал");
    }

    #[test]
    fn number_format_for_excel() {
        assert_eq!(num(2.0), "2");
        assert_eq!(num(1.5), "1,5");
    }
}
