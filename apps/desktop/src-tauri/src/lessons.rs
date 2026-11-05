//! Уроки и участники (журнал): урок объединяет подписавшихся учеников,
//! в нём учитель запускает работы.

use crate::error::{AppError, AppResult};
use crate::journal::{clean_name, new_id, sort_key, Journal};
use crate::works::CodeTarget;
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

/// Режим подписи учеников в уроке.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum LessonMode {
    /// Ученик сам вводит фамилию и имя.
    Open,
    /// Ученик выбирает себя из списка класса.
    Named,
}

impl LessonMode {
    fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Named => "named",
        }
    }

    fn parse(s: &str) -> Self {
        if s == "named" {
            Self::Named
        } else {
            Self::Open
        }
    }
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Lesson {
    pub id: String,
    pub mode: LessonMode,
    pub class_id: Option<String>,
    pub class_name: Option<String>,
    pub started_at: u64,
    pub ended_at: Option<u64>,
    /// Код урока в адресе (http://ip:port/КОД). Пустой — код не нужен (уроки старых версий).
    pub join_code: String,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Participant {
    pub id: String,
    pub lesson_id: String,
    pub student_id: Option<String>,
    pub name: String,
    pub joined_at: u64,
}

/// Как ученик подписывается: выбирает себя из списка или вводит имя.
#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct JoinRequest {
    pub lesson_id: String,
    pub student_id: Option<String>,
    pub name: Option<String>,
    /// Код урока из адреса страницы.
    #[serde(default)]
    pub code: Option<String>,
}

#[derive(Debug)]
pub struct Joined {
    pub participant: Participant,
    /// Секрет телефона: по нему ученик остаётся собой после перезагрузки страницы.
    pub token: String,
}

/// Минимальная длина имени в открытом режиме.
const MIN_NAME_LEN: usize = 2;

const LESSON_SELECT: &str = "SELECT l.id, l.mode, l.class_id, c.name, l.started_at, l.ended_at, l.join_code
     FROM lessons l LEFT JOIN classes c ON c.id = l.class_id";

fn lesson_from_row(r: &Row) -> rusqlite::Result<Lesson> {
    Ok(Lesson {
        id: r.get(0)?,
        mode: LessonMode::parse(&r.get::<_, String>(1)?),
        class_id: r.get(2)?,
        class_name: r.get(3)?,
        started_at: r.get::<_, i64>(4)? as u64,
        ended_at: r.get::<_, Option<i64>>(5)?.map(|v| v as u64),
        join_code: r.get(6)?,
    })
}

/// Буквы и цифры без похожих (0/O, 1/I/L) — код легко прочитать с проектора и набрать.
const CODE_ALPHABET: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
const CODE_LEN: usize = 5;

pub fn new_join_code() -> String {
    (0..CODE_LEN).map(|_| CODE_ALPHABET[fastrand::usize(..CODE_ALPHABET.len())] as char).collect()
}

/// Код из адреса совпадает с кодом урока (без учёта регистра и пробелов).
pub fn code_matches(lesson: &Lesson, code: Option<&str>) -> bool {
    lesson.join_code.is_empty() || code.is_some_and(|c| c.trim().eq_ignore_ascii_case(&lesson.join_code))
}

fn participant_from_row(r: &Row) -> rusqlite::Result<Participant> {
    Ok(Participant {
        id: r.get(0)?,
        lesson_id: r.get(1)?,
        student_id: r.get(2)?,
        name: r.get(3)?,
        joined_at: r.get::<_, i64>(4)? as u64,
    })
}

const PARTICIPANT_COLUMNS: &str = "id, lesson_id, student_id, name, joined_at";

impl Journal {
    pub fn start_lesson(&self, mode: LessonMode, class_id: Option<&str>, now: u64) -> AppResult<Lesson> {
        if self.active_lesson()?.is_some() {
            return Err(AppError::new("Урок уже идёт — сначала завершите его"));
        }
        let class_id = match mode {
            LessonMode::Open => None,
            LessonMode::Named => {
                let id = class_id.ok_or_else(|| AppError::new("Выберите класс"))?;
                if self.students(id)?.is_empty() {
                    return Err(AppError::new("В классе нет учеников — добавьте их в разделе «Классы»"));
                }
                Some(id)
            }
        };
        self.conn().execute(
            "INSERT INTO lessons (id, mode, class_id, started_at, join_code) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![new_id(), mode.as_str(), class_id, now as i64, new_join_code()],
        )?;
        self.active_lesson()?
            .ok_or_else(|| AppError::new("Не удалось начать урок"))
    }

    pub fn active_lesson(&self) -> AppResult<Option<Lesson>> {
        Ok(self
            .conn()
            .query_row(
                &format!("{LESSON_SELECT} WHERE l.ended_at IS NULL ORDER BY l.started_at DESC LIMIT 1"),
                [],
                lesson_from_row,
            )
            .optional()?)
    }

    pub fn lesson(&self, id: &str) -> AppResult<Option<Lesson>> {
        Ok(self
            .conn()
            .query_row(&format!("{LESSON_SELECT} WHERE l.id = ?1"), params![id], lesson_from_row)
            .optional()?)
    }

    /// Уроки, в которых проводились работы, — новые сверху.
    pub fn lessons_with_works(&self, limit: u32) -> AppResult<Vec<Lesson>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(&format!(
            "{LESSON_SELECT} WHERE EXISTS (SELECT 1 FROM works w WHERE w.lesson_id = l.id)
             ORDER BY l.started_at DESC LIMIT ?1"
        ))?;
        let list = stmt.query_map(params![limit], lesson_from_row)?.collect::<Result<Vec<_>, _>>()?;
        Ok(list)
    }

    /// Новый код урока: подключённые остаются, старый QR больше не пускает.
    pub fn set_join_code(&self, lesson_id: &str, code: &str) -> AppResult<()> {
        self.conn()
            .execute("UPDATE lessons SET join_code = ?2 WHERE id = ?1", params![lesson_id, code])?;
        Ok(())
    }

    pub fn end_lesson(&self, id: &str, now: u64) -> AppResult<()> {
        let works = self.running_works(id)?;
        let mut results = Vec::new();
        for work in &works {
            let doc = self.work_doc(&work.id)?;
            for attempt in self.attempts(&work.id)? {
                if attempt.status == crate::works::AttemptStatus::InProgress {
                    results.push((attempt.id.clone(), self.attempt_score(&doc, &attempt.id)?));
                }
            }
        }
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        for (attempt_id, score) in results {
            tx.execute("UPDATE attempts SET status = 'closed', submitted_at = ?2, score = ?3 WHERE id = ?1 AND status = 'in_progress'", params![attempt_id, now as i64, score])?;
        }
        tx.execute("UPDATE works SET ended_at = ?2 WHERE lesson_id = ?1 AND ended_at IS NULL", params![id, now as i64])?;
        tx.execute("UPDATE lessons SET ended_at = ?2 WHERE id = ?1 AND ended_at IS NULL", params![id, now as i64])?;
        tx.commit()?;
        Ok(())
    }

    /// Close stale lessons through the ordinary grading path.
    pub fn end_stale_lessons(&self, now: u64, max_age_ms: u64) -> AppResult<()> {
        let ids: Vec<String> = self.conn().prepare("SELECT id FROM lessons WHERE ended_at IS NULL AND started_at < ?1")?
            .query_map([now.saturating_sub(max_age_ms) as i64], |r| r.get(0))?.collect::<Result<_, _>>()?;
        for id in ids { self.end_lesson(&id, now)?; }
        Ok(())
    }

    pub fn participants(&self, lesson_id: &str) -> AppResult<Vec<Participant>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(&format!(
            "SELECT {PARTICIPANT_COLUMNS} FROM participants WHERE lesson_id = ?1 AND removed = 0"
        ))?;
        let mut list = stmt
            .query_map(params![lesson_id], participant_from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        list.sort_by_key(|p| sort_key(&p.name));
        Ok(list)
    }

    pub fn join_lesson(&self, req: &JoinRequest, now: u64) -> AppResult<Joined> {
        let lesson = self
            .active_lesson()?
            .filter(|l| l.id == req.lesson_id)
            .ok_or_else(|| AppError::new("Урок уже завершён"))?;
        let target = self
            .code_target(&lesson, req.code.as_deref())?
            .ok_or_else(|| AppError::new("Этот QR-код устарел — отсканируйте QR-код на экране учителя ещё раз"))?;
        let taken = self.participants(&lesson.id)?;

        let (student_id, name) = match lesson.mode {
            LessonMode::Named => {
                let student_id = req.student_id.as_deref().ok_or_else(|| AppError::new("Выберите себя из списка"))?;
                let class_id = lesson.class_id.as_deref().unwrap_or_default();
                let student = self
                    .students(class_id)?
                    .into_iter()
                    .find(|s| s.id == student_id)
                    .ok_or_else(|| AppError::new("Такого ученика нет в списке класса"))?;
                if let CodeTarget::Work(w) = &target {
                    if !self.work_open_to(w, student_id)? {
                        return Err(AppError::new("Эта работа выдана другим ученикам — отсканируйте свой QR-код"));
                    }
                }
                if taken.iter().any(|p| p.student_id.as_deref() == Some(student_id)) {
                    return Err(AppError::new(
                        "Это имя уже выбрано на другом телефоне. Если это вы — попросите учителя сбросить его.",
                    ));
                }
                (Some(student.id), student.name)
            }
            LessonMode::Open => {
                let name = clean_name(req.name.as_deref().unwrap_or_default());
                if name.chars().count() < MIN_NAME_LEN {
                    return Err(AppError::new("Введите фамилию и имя"));
                }
                if taken.iter().any(|p| sort_key(&p.name) == sort_key(&name)) {
                    return Err(AppError::new(
                        "Ученик с таким именем уже подключён. Если это вы — попросите учителя сбросить его.",
                    ));
                }
                (None, name)
            }
        };

        let participant = Participant {
            id: new_id(),
            lesson_id: lesson.id,
            student_id,
            name,
            joined_at: now,
        };
        let token = new_id();
        self.conn().execute(
            "INSERT INTO participants (id, lesson_id, student_id, name, token, joined_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                participant.id,
                participant.lesson_id,
                participant.student_id,
                participant.name,
                token,
                now as i64
            ],
        )?;
        if let CodeTarget::Work(w) = &target {
            self.assign_to_work(w, participant.student_id.as_deref().unwrap_or(&participant.id))?;
        }
        Ok(Joined { participant, token })
    }

    /// Участник по токену телефона — только в идущем уроке и если его не сбросили.
    /// Late visibility observations may arrive after the lesson ends; reset identities remain revoked.
    pub fn participant_for_activity(&self, token: &str) -> AppResult<Option<Participant>> {
        let id: Option<String> = self.conn().query_row("SELECT id FROM participants WHERE token = ?1 AND removed = 0", [token], |r| r.get(0)).optional()?;
        match id { Some(id) => self.participant(&id), None => Ok(None) }
    }

    pub fn participant_by_token(&self, token: &str) -> AppResult<Option<Participant>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT p.id, p.lesson_id, p.student_id, p.name, p.joined_at
                 FROM participants p JOIN lessons l ON l.id = p.lesson_id
                 WHERE p.token = ?1 AND p.removed = 0 AND l.ended_at IS NULL",
                params![token],
                participant_from_row,
            )
            .optional()?)
    }

    pub fn participant(&self, id: &str) -> AppResult<Option<Participant>> {
        Ok(self
            .conn()
            .query_row(
                &format!("SELECT {PARTICIPANT_COLUMNS} FROM participants WHERE id = ?1"),
                params![id],
                participant_from_row,
            )
            .optional()?)
    }

    /// Сбрасывает подпись: телефон вернётся к выбору имени, имя снова свободно.
    pub fn remove_participant(&self, id: &str) -> AppResult<()> {
        self.conn()
            .execute("UPDATE participants SET removed = 1 WHERE id = ?1", params![id])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named_setup() -> (Journal, Lesson, Vec<crate::journal::Student>) {
        let j = Journal::in_memory().unwrap();
        let c = j.create_class("5А", 1).unwrap();
        let students = j
            .add_students(&c.id, &["Иванов Иван".into(), "Петрова Анна".into()], 1)
            .unwrap()
            .added;
        let l = j.start_lesson(LessonMode::Named, Some(&c.id), 10).unwrap();
        (j, l, students)
    }

    fn join_named(j: &Journal, l: &Lesson, student_id: &str) -> AppResult<Joined> {
        j.join_lesson(
            &JoinRequest { lesson_id: l.id.clone(), student_id: Some(student_id.into()), name: None, code: Some(l.join_code.clone()) },
            20,
        )
    }

    fn join_open(j: &Journal, l: &Lesson, name: &str) -> AppResult<Joined> {
        j.join_lesson(&JoinRequest { lesson_id: l.id.clone(), student_id: None, name: Some(name.into()), code: Some(l.join_code.clone()) }, 20)
    }

    #[test]
    fn only_one_active_lesson() {
        let j = Journal::in_memory().unwrap();
        let l = j.start_lesson(LessonMode::Open, None, 1).unwrap();
        assert!(j.start_lesson(LessonMode::Open, None, 2).is_err());
        j.end_lesson(&l.id, 3).unwrap();
        assert!(j.active_lesson().unwrap().is_none());
        assert!(j.start_lesson(LessonMode::Open, None, 4).is_ok());
    }

    #[test]
    fn named_lesson_requires_class_with_students() {
        let j = Journal::in_memory().unwrap();
        assert!(j.start_lesson(LessonMode::Named, None, 1).is_err());
        let c = j.create_class("5А", 1).unwrap();
        assert!(j.start_lesson(LessonMode::Named, Some(&c.id), 1).is_err());
    }

    #[test]
    fn named_join_takes_name_once_and_reset_frees_it() {
        let (j, l, s) = named_setup();
        assert_eq!(l.class_name.as_deref(), Some("5А"));
        let joined = join_named(&j, &l, &s[0].id).unwrap();
        assert_eq!(joined.participant.name, "Иванов Иван");
        assert!(join_named(&j, &l, &s[0].id).is_err());

        let me = j.participant_by_token(&joined.token).unwrap().unwrap();
        assert_eq!(me.id, joined.participant.id);

        j.remove_participant(&me.id).unwrap();
        assert!(j.participant_by_token(&joined.token).unwrap().is_none());
        assert!(join_named(&j, &l, &s[0].id).is_ok());
    }

    #[test]
    fn named_join_rejects_student_from_other_class() {
        let (j, l, _) = named_setup();
        let other = j.create_class("6Б", 1).unwrap();
        let stranger = j.add_students(&other.id, &["Чужой Ученик".into()], 1).unwrap().added;
        assert!(join_named(&j, &l, &stranger[0].id).is_err());
    }

    #[test]
    fn open_join_validates_and_dedupes_names() {
        let j = Journal::in_memory().unwrap();
        let l = j.start_lesson(LessonMode::Open, None, 1).unwrap();
        assert!(join_open(&j, &l, " я ").is_err());
        join_open(&j, &l, "Сидоров  Олег").unwrap();
        assert!(join_open(&j, &l, "сидоров олег").is_err());
        let names: Vec<_> = j.participants(&l.id).unwrap().into_iter().map(|p| p.name).collect();
        assert_eq!(names, ["Сидоров Олег"]);
    }

    #[test]
    fn token_invalid_after_lesson_ends_and_join_rejected() {
        let j = Journal::in_memory().unwrap();
        let l = j.start_lesson(LessonMode::Open, None, 1).unwrap();
        let joined = join_open(&j, &l, "Сидоров Олег").unwrap();
        j.end_lesson(&l.id, 2).unwrap();
        assert!(j.participant_by_token(&joined.token).unwrap().is_none());
        assert_eq!(join_open(&j, &l, "Новиков Илья").unwrap_err().0, "Урок уже завершён");
    }

    #[test]
    fn join_needs_current_code() {
        let j = Journal::in_memory().unwrap();
        let l = j.start_lesson(LessonMode::Open, None, 1).unwrap();
        assert_eq!(l.join_code.len(), CODE_LEN);
        let req = |code: Option<&str>, name: &str| JoinRequest {
            lesson_id: l.id.clone(),
            student_id: None,
            name: Some(name.into()),
            code: code.map(String::from),
        };
        assert!(j.join_lesson(&req(None, "Без Кода"), 2).is_err());
        assert!(j.join_lesson(&req(Some("ZZZZZ"), "Чужой Код"), 2).is_err());
        // Регистр и пробелы не важны — код могут набрать вручную.
        let lower = format!(" {} ", l.join_code.to_lowercase());
        let first = j.join_lesson(&req(Some(&lower), "Первый Ученик"), 2).unwrap();

        // Новый код: подключённые остаются, старый код больше не пускает.
        j.set_join_code(&l.id, "NEW22").unwrap();
        assert!(j.participant_by_token(&first.token).unwrap().is_some());
        assert!(j.join_lesson(&req(Some(&l.join_code), "Опоздавший"), 3).is_err());
        assert!(j.join_lesson(&req(Some("new22"), "Опоздавший"), 3).is_ok());
    }

    #[test]
    fn stale_lessons_are_ended() {
        let j = Journal::in_memory().unwrap();
        j.start_lesson(LessonMode::Open, None, 1_000).unwrap();
        j.end_stale_lessons(2_000, 5_000).unwrap();
        assert!(j.active_lesson().unwrap().is_some());
        j.end_stale_lessons(10_000, 5_000).unwrap();
        assert!(j.active_lesson().unwrap().is_none());
    }
}
