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
    /// Сколько раз учитель напоминал ученику («Проснись!») за урок.
    pub warnings: u32,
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
/// Длинное имя заняло бы журнал сравнением на каждом входе.
const MAX_NAME_LEN: usize = 100;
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

/// Постоянный код кабинета: напечатанный заранее QR-плакат, которым уроки начинаются.
/// Урок при старте берёт код себе; между уроками телефон по этому коду видит «Ждём начала урока».
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RoomCode {
    pub id: String,
    pub code: String,
    pub label: String,
    pub created_at: u64,
    pub last_used_at: Option<u64>,
}

/// Свой код: буквы и цифры без пробелов. Алфавит шире `CODE_ALPHABET`, потому что
/// плакат сканируют, а не набирают с бумаги.
const ROOM_CODE_MIN: usize = 3;
const ROOM_CODE_MAX: usize = 10;

/// Нормализует введённый учителем код; None — если в нём недопустимые символы или длина.
pub fn clean_room_code(code: &str) -> Option<String> {
    let code = code.trim().to_uppercase();
    let ok = (ROOM_CODE_MIN..=ROOM_CODE_MAX).contains(&code.chars().count())
        && code.chars().all(|c| c.is_ascii_alphanumeric());
    ok.then_some(code)
}

const ROOM_CODE_COLUMNS: &str = "id, code, label, created_at, last_used_at";

fn room_code_from_row(r: &Row) -> rusqlite::Result<RoomCode> {
    Ok(RoomCode {
        id: r.get(0)?,
        code: r.get(1)?,
        label: r.get(2)?,
        created_at: r.get::<_, i64>(3)? as u64,
        last_used_at: r.get::<_, Option<i64>>(4)?.map(|v| v as u64),
    })
}

fn participant_from_row(r: &Row) -> rusqlite::Result<Participant> {
    Ok(Participant {
        id: r.get(0)?,
        lesson_id: r.get(1)?,
        student_id: r.get(2)?,
        name: r.get(3)?,
        joined_at: r.get::<_, i64>(4)? as u64,
        warnings: r.get::<_, i64>(5)? as u32,
    })
}

const PARTICIPANT_COLUMNS: &str = "id, lesson_id, student_id, name, joined_at, warnings";

impl Journal {
    /// Начать урок. `room_code_id` — постоянный код кабинета (см. «Коды кабинетов»):
    /// урок занимает его себе, иначе код генерируется случайный.
    pub fn start_lesson(
        &self,
        mode: LessonMode,
        class_id: Option<&str>,
        room_code_id: Option<&str>,
        now: u64,
    ) -> AppResult<Lesson> {
        self.atomic(|| {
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
            let join_code = match room_code_id {
                Some(id) => {
                    let code = self.room_code(id)?.ok_or_else(|| AppError::new("Этот код кабинета уже удалён — выберите другой"))?;
                    self.conn().execute(
                        "UPDATE room_codes SET last_used_at = ?2 WHERE id = ?1",
                        params![id, now as i64],
                    )?;
                    code.code
                }
                None => new_join_code(),
            };
            self.conn().execute(
                "INSERT INTO lessons (id, mode, class_id, started_at, join_code) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![new_id(), mode.as_str(), class_id, now as i64, join_code],
            )?;
            self.active_lesson()?
                .ok_or_else(|| AppError::new("Не удалось начать урок"))
        })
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

    // ── Коды кабинетов: постоянные QR-плакаты, которыми начинают уроки ────────

    pub fn room_codes(&self) -> AppResult<Vec<RoomCode>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(&format!("SELECT {ROOM_CODE_COLUMNS} FROM room_codes ORDER BY label"))?;
        let list = stmt.query_map([], room_code_from_row)?.collect::<Result<Vec<_>, _>>()?;
        Ok(list)
    }

    fn room_code(&self, id: &str) -> AppResult<Option<RoomCode>> {
        let conn = self.conn();
        Ok(conn
            .query_row(
                &format!("SELECT {ROOM_CODE_COLUMNS} FROM room_codes WHERE id = ?1"),
                params![id],
                room_code_from_row,
            )
            .optional()?)
    }

    /// Создать код кабинета. Без `code` — случайный; свой код проходит нормализацию
    /// (верхний регистр) и не должен совпадать с уже созданными или активным уроком.
    pub fn room_code_create(&self, label: &str, code: Option<&str>, now: u64) -> AppResult<RoomCode> {
        self.atomic(|| {
            let label = label.trim();
            if label.is_empty() {
                return Err(AppError::new("Напишите подпись, например «Кабинет 302»"));
            }
            let code = match code.map(str::trim).filter(|c| !c.is_empty()) {
                Some(custom) => {
                    let code = clean_room_code(custom).ok_or_else(|| {
                        AppError::new("Код — из букв и цифр, от 3 до 10 знаков, без пробелов")
                    })?;
                    if self.room_code_taken(&code)? {
                        return Err(AppError::new("Такой код уже есть"));
                    }
                    code
                }
                None => {
                    // Столкновение маловероятно, но проверяем — код уникален среди кабинетов и урока.
                    loop {
                        let code = new_join_code();
                        if !self.room_code_taken(&code)? {
                            break code;
                        }
                    }
                }
            };
            let id = new_id();
            self.conn().execute(
                "INSERT INTO room_codes (id, code, label, created_at, last_used_at) VALUES (?1, ?2, ?3, ?4, NULL)",
                params![id, code, label, now as i64],
            )?;
            Ok(RoomCode { id, code, label: label.to_string(), created_at: now, last_used_at: None })
        })
    }

    /// Код занят: уже создан как код кабинета или это код идущего урока.
    fn room_code_taken(&self, code: &str) -> AppResult<bool> {
        if self.active_lesson()?.is_some_and(|l| l.join_code.eq_ignore_ascii_case(code)) {
            return Ok(true);
        }
        Ok(self.room_codes()?.iter().any(|rc| rc.code.eq_ignore_ascii_case(code)))
    }

    pub fn room_code_rename(&self, id: &str, label: &str) -> AppResult<()> {
        let label = label.trim();
        if label.is_empty() {
            return Err(AppError::new("Напишите подпись, например «Кабинет 302»"));
        }
        self.conn()
            .execute("UPDATE room_codes SET label = ?2 WHERE id = ?1", params![id, label])?;
        Ok(())
    }

    /// Удалить код кабинета. Идущий урок, который занял этот код, продолжается:
    /// он хранит копию кода у себя.
    pub fn room_code_delete(&self, id: &str) -> AppResult<()> {
        self.conn().execute("DELETE FROM room_codes WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn end_lesson(&self, id: &str, now: u64) -> AppResult<()> {
        self.atomic(|| {
            for work in self.running_works(id)? {
                self.end_work(&work.id, now)?;
            }
            self.conn()
                .execute("UPDATE lessons SET ended_at = ?2 WHERE id = ?1 AND ended_at IS NULL", params![id, now as i64])?;
            Ok(())
        })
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
        if req.name.as_ref().is_some_and(|n| n.len() > MAX_NAME_LEN * 4) {
            return Err(AppError::new("Слишком длинное имя"));
        }
        self.atomic(|| {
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
                    if name.chars().count() > MAX_NAME_LEN {
                        return Err(AppError::new("Слишком длинное имя"));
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
                warnings: 0,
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
            self.continue_work(&participant)?;
            if let CodeTarget::Work(w) = &target {
                self.assign_to_work(w, participant.student_id.as_deref().unwrap_or(&participant.id))?;
            }
            let participant = self.participant(&participant.id)?.unwrap_or(participant);
            Ok(Joined { participant, token })
        })
    }

    /// Вернулся сброшенный ученик: его попытки, ответы, уходы и предупреждения переходят к новой подписи.
    fn continue_work(&self, new: &Participant) -> AppResult<()> {
        let removed: Vec<Participant> = {
            let conn = self.conn();
            let mut stmt = conn.prepare(&format!(
                "SELECT {PARTICIPANT_COLUMNS} FROM participants
                 WHERE lesson_id = ?1 AND removed = 1 AND continued_by IS NULL ORDER BY rowid DESC"
            ))?;
            let list = stmt.query_map([&new.lesson_id], participant_from_row)?.collect::<Result<_, _>>()?;
            list
        };
        for old in removed {
            let same = match &new.student_id {
                Some(id) => old.student_id.as_ref() == Some(id),
                None => old.student_id.is_none() && sort_key(&old.name) == sort_key(&new.name),
            };
            // Попытка в каждой работе одна: если их несколько, продолжается последняя.
            let moved = same
                && self.conn().execute(
                    "UPDATE OR IGNORE attempts SET participant_id = ?2 WHERE participant_id = ?1 AND discarded = 0",
                    [&old.id, &new.id],
                )? > 0;
            if !moved {
                continue;
            }
            self.conn().execute("UPDATE attempts SET discarded = 1 WHERE participant_id = ?1", [&old.id])?;
            self.conn().execute("UPDATE participants SET continued_by = ?2 WHERE id = ?1", [&old.id, &new.id])?;
            self.conn().execute(
                "UPDATE participants SET warnings = MAX(warnings, ?2) WHERE id = ?1",
                params![new.id, old.warnings],
            )?;
            // В открытом режиме личная работа выдана подписи, а не ученику из списка.
            for w in self.lesson_works(&new.lesson_id)? {
                if w.assignees.as_ref().is_some_and(|l| l.contains(&old.id)) {
                    self.assign_to_work(&w, &new.id)?;
                }
            }
        }
        Ok(())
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
                "SELECT p.id, p.lesson_id, p.student_id, p.name, p.joined_at, p.warnings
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
    /// Сброс, после которого имя начинает идущие работы заново: под ним писал другой ученик.
    pub fn remove_and_discard(&self, id: &str) -> AppResult<()> {
        self.atomic(|| {
            self.conn().execute(
                "UPDATE attempts SET discarded = 1
                 WHERE participant_id = ?1 AND work_id IN (SELECT id FROM works WHERE ended_at IS NULL)",
                [id],
            )?;
            self.remove_participant(id)
        })
    }

    /// Токен гаснет, имя свободно. Вернувшийся под тем же именем продолжит свою работу.
    pub fn remove_participant(&self, id: &str) -> AppResult<()> {
        self.conn()
            .execute("UPDATE participants SET removed = 1 WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// «Проснись!»: счётчик предупреждений ученика за урок растёт на единицу.
    pub fn warn_participant(&self, id: &str) -> AppResult<()> {
        let changed = self
            .conn()
            .execute("UPDATE participants SET warnings = warnings + 1 WHERE id = ?1 AND removed = 0", params![id])?;
        if changed == 0 {
            return Err(AppError::new("Ученик уже отключился — кнопка не нужна"));
        }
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
        let l = j.start_lesson(LessonMode::Named, Some(&c.id), None, 10).unwrap();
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
        let l = j.start_lesson(LessonMode::Open, None, None, 1).unwrap();
        assert!(j.start_lesson(LessonMode::Open, None, None, 2).is_err());
        j.end_lesson(&l.id, 3).unwrap();
        assert!(j.active_lesson().unwrap().is_none());
        assert!(j.start_lesson(LessonMode::Open, None, None, 4).is_ok());
    }

    #[test]
    fn named_lesson_requires_class_with_students() {
        let j = Journal::in_memory().unwrap();
        assert!(j.start_lesson(LessonMode::Named, None, None, 1).is_err());
        let c = j.create_class("5А", 1).unwrap();
        assert!(j.start_lesson(LessonMode::Named, Some(&c.id), None, 1).is_err());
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
        let l = j.start_lesson(LessonMode::Open, None, None, 1).unwrap();
        assert!(join_open(&j, &l, " я ").is_err());
        join_open(&j, &l, "Сидоров  Олег").unwrap();
        assert!(join_open(&j, &l, "сидоров олег").is_err());
        let names: Vec<_> = j.participants(&l.id).unwrap().into_iter().map(|p| p.name).collect();
        assert_eq!(names, ["Сидоров Олег"]);
    }

    #[test]
    fn token_invalid_after_lesson_ends_and_join_rejected() {
        let j = Journal::in_memory().unwrap();
        let l = j.start_lesson(LessonMode::Open, None, None, 1).unwrap();
        let joined = join_open(&j, &l, "Сидоров Олег").unwrap();
        j.end_lesson(&l.id, 2).unwrap();
        assert!(j.participant_by_token(&joined.token).unwrap().is_none());
        assert_eq!(join_open(&j, &l, "Новиков Илья").unwrap_err().0, "Урок уже завершён");
    }

    #[test]
    fn join_needs_current_code() {
        let j = Journal::in_memory().unwrap();
        let l = j.start_lesson(LessonMode::Open, None, None, 1).unwrap();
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
        j.start_lesson(LessonMode::Open, None, None, 1_000).unwrap();
        j.end_stale_lessons(2_000, 5_000).unwrap();
        assert!(j.active_lesson().unwrap().is_some());
        j.end_stale_lessons(10_000, 5_000).unwrap();
        assert!(j.active_lesson().unwrap().is_none());
    }

    // ── Коды кабинетов ────────────────────────────────────────────────────

    #[test]
    fn room_code_validates_custom_value() {
        let j = Journal::in_memory().unwrap();
        // Свой код нормализуется (регистр) и проверяется на алфавит и длину.
        assert!(j.room_code_create("Кабинет 302", Some(" 12 "), 1).is_err(), "короче 3 знаков");
        assert!(j.room_code_create("Кабинет 302", Some("этот код"), 1).is_err(), "русские буквы не подходят");
        assert!(j.room_code_create("Кабинет 302", Some("очень длинный код"), 1).is_err(), "длиннее 10");
        let rc = j.room_code_create("Кабинет 302", Some("ab12"), 1).unwrap();
        assert_eq!(rc.code, "AB12");
        assert_eq!(rc.label, "Кабинет 302");
        // Дубликат не пускается — даже в другом регистре.
        assert!(j.room_code_create("Другой кабинет", Some("ab12"), 2).is_err());
        // Без своего кода — генерируется случайный из 5 знаков.
        let generated = j.room_code_create("Кабинет 404", None, 2).unwrap();
        assert_eq!(generated.code.len(), CODE_LEN);
        assert_ne!(generated.code, rc.code);
        assert_eq!(j.room_codes().unwrap().len(), 2);
    }

    #[test]
    fn room_code_rejects_code_of_running_lesson() {
        let j = Journal::in_memory().unwrap();
        let l = j.start_lesson(LessonMode::Open, None, None, 1).unwrap();
        assert!(j.room_code_create("Кабинет", Some(&l.join_code), 2).is_err());
    }

    #[test]
    fn lesson_occupies_room_code_and_updates_last_used() {
        let j = Journal::in_memory().unwrap();
        let c = j.create_class("5А", 1).unwrap();
        let s = j
            .add_students(&c.id, &["Иванов Иван".into(), "Петрова Анна".into()], 1)
            .unwrap()
            .added;
        let rc = j.room_code_create("Кабинет 302", Some("ABC23"), 1).unwrap();
        let l = j.start_lesson(LessonMode::Named, Some(&c.id), Some(&rc.id), 20).unwrap();
        // Урок носит код кабинета, и по нему можно подписаться (регистр не важен).
        assert_eq!(l.join_code, "ABC23");
        let joined = j
            .join_lesson(
                &JoinRequest { lesson_id: l.id.clone(), student_id: Some(s[0].id.clone()), name: None, code: Some("abc23".into()) },
                30,
            )
            .unwrap();
        assert_eq!(joined.participant.name, "Иванов Иван");
        let rc = j.room_codes().unwrap().into_iter().next().unwrap();
        assert_eq!(rc.last_used_at, Some(20));
        // «Новый QR» перекрывает печатный код до следующего урока с ним.
        j.set_join_code(&l.id, "NEW22").unwrap();
        assert!(j
            .join_lesson(
                &JoinRequest { lesson_id: l.id.clone(), student_id: Some(s[1].id.clone()), name: None, code: Some("ABC23".into()) },
                40,
            )
            .is_err());
        j.end_lesson(&l.id, 50).unwrap();
        let l2 = j.start_lesson(LessonMode::Open, None, Some(&rc.id), 60).unwrap();
        assert_eq!(l2.join_code, "ABC23", "плакат снова работает");
    }

    #[test]
    fn room_code_delete_does_not_break_running_lesson() {
        let j = Journal::in_memory().unwrap();
        let rc = j.room_code_create("Кабинет 302", None, 1).unwrap();
        let l = j.start_lesson(LessonMode::Open, None, Some(&rc.id), 2).unwrap();
        let joined = join_open(&j, &l, "Сидоров Олег").unwrap();
        j.room_code_delete(&rc.id).unwrap();
        assert!(j.room_codes().unwrap().is_empty());
        // Идущий урок хранит копию кода: подключение и подпись работают.
        assert!(j.participant_by_token(&joined.token).unwrap().is_some());
        assert!(join_open(&j, &l, "Новиков Илья").is_ok());
        // Начать урок по удалённому коду нельзя.
        assert!(j.start_lesson(LessonMode::Open, None, Some(&rc.id), 3).is_err());
    }

    #[test]
    fn room_code_rename_requires_label() {
        let j = Journal::in_memory().unwrap();
        let rc = j.room_code_create("Кабинет 302", None, 1).unwrap();
        j.room_code_rename(&rc.id, "  Левое крыло ").unwrap();
        assert_eq!(j.room_codes().unwrap()[0].label, "Левое крыло");
        assert!(j.room_code_rename(&rc.id, "   ").is_err());
    }

    #[test]
    fn warnings_count_per_participant_and_stop_after_reset() {
        let j = Journal::in_memory().unwrap();
        let l = j.start_lesson(LessonMode::Open, None, None, 10).unwrap();
        let a = join_open(&j, &l, "Сидоров Олег").unwrap().participant;
        let b = join_open(&j, &l, "Иванов Иван").unwrap().participant;
        j.warn_participant(&a.id).unwrap();
        j.warn_participant(&a.id).unwrap();
        assert_eq!(j.participant(&a.id).unwrap().unwrap().warnings, 2);
        assert_eq!(j.participant(&b.id).unwrap().unwrap().warnings, 0, "чужие напоминания не считаются");
        j.remove_participant(&a.id).unwrap();
        assert!(j.warn_participant(&a.id).is_err(), "сброшенному ученику не напоминают");
    }

    /// Урок с начатой работой: ученик ответил верно, ушёл со страницы и получил предупреждение.
    fn started(mode: LessonMode) -> (Journal, Lesson, JoinRequest, Participant, crate::works::Work) {
        let j = Journal::in_memory().unwrap();
        let class = j.create_class("5А", 1).unwrap();
        let student = j.add_students(&class.id, &["Иванов Иван".into()], 1).unwrap().added.remove(0);
        let named = mode == LessonMode::Named;
        let l = j.start_lesson(mode, named.then_some(class.id.as_str()), None, 1000).unwrap();
        let req = JoinRequest {
            lesson_id: l.id.clone(),
            student_id: named.then_some(student.id),
            name: (!named).then(|| "Иванов Иван".into()),
            code: Some(l.join_code.clone()),
        };
        let p = j.join_lesson(&req, 1000).unwrap().participant;
        let doc = crate::works::tests::sample_doc();
        let w = j.start_work(&l.id, &doc, None, &Default::default(), None, 1000).unwrap();
        let a = j.open_attempt(&w, &p.id, 1100).unwrap();
        let q = doc.questions.iter().find(|q| q.kind == "single").unwrap();
        let right = q.options.iter().find(|o| o.correct).unwrap().id.clone();
        j.save_answer(&w, &a, &q.id, &crate::answer::Answer::Choice(vec![right]), 1200).unwrap();
        let event = |id: &str, at, hidden| crate::activity::ActivityEvent { id: id.into(), at, hidden };
        j.record_activity(&a, &w, &[event("1", 1300, true), event("2", 1400, false)], 1500).unwrap();
        j.warn_participant(&p.id).unwrap();
        (j, l, req, p, w)
    }

    #[test]
    fn returned_pupil_continues_the_same_work() {
        for mode in [LessonMode::Named, LessonMode::Open] {
            let (j, l, req, old, w) = started(mode);
            let before = j.attempt(&w.id, &old.id).unwrap().unwrap();
            // Два сброса подряд: продолжается всё та же попытка.
            j.remove_participant(&old.id).unwrap();
            let middle = j.join_lesson(&req, 1600).unwrap().participant;
            j.remove_participant(&middle.id).unwrap();
            let new = j.join_lesson(&req, 1700).unwrap().participant;
            assert_eq!(new.warnings, 1);
            let a = j.open_attempt(&w, &new.id, 1800).unwrap();
            assert_eq!(a.id, before.id);
            assert_eq!(j.answers(&a.id).unwrap().len(), 1);
            assert_eq!(j.activity_summary(&a, &w, 2000).unwrap().count, 1);

            j.end_lesson(&l.id, 3000).unwrap();
            let r = crate::history::work_results(&j, &w.id).unwrap();
            assert_eq!(r.rows.len(), 1);
            assert!(r.rows[0].score.unwrap() > 0.0 && r.absent.is_empty());
        }
    }

    #[test]
    fn late_answers_of_the_old_phone_follow_the_pupil() {
        let (j, l, req, old, w) = started(LessonMode::Named);
        let token: String = j.conn().query_row("SELECT token FROM participants WHERE id = ?1", [&old.id], |r| r.get(0)).unwrap();
        j.remove_participant(&old.id).unwrap();
        let new = j.join_lesson(&req, 1600).unwrap().participant;
        j.end_lesson(&l.id, 3000).unwrap();
        let owner = j.participant_for_late_answers(&token).unwrap().unwrap();
        assert_eq!(owner.id, new.id);
        assert!(j.save_late_answers(&owner, &w.id, &Default::default(), 3100).is_ok());
    }

    #[test]
    fn started_over_attempt_is_out_of_totals() {
        let (j, l, req, old, w) = started(LessonMode::Named);
        let first = j.attempt(&w.id, &old.id).unwrap().unwrap();
        j.remove_and_discard(&old.id).unwrap();
        assert!(j.work_progress(&w).unwrap().is_empty());
        let new = j.join_lesson(&req, 1600).unwrap().participant;
        assert_eq!(new.warnings, 0);
        assert_ne!(j.open_attempt(&w, &new.id, 1700).unwrap().id, first.id);
        j.end_lesson(&l.id, 3000).unwrap();
        let r = crate::history::work_results(&j, &w.id).unwrap();
        assert_eq!((r.rows.len(), r.rows[0].score), (1, Some(0.0)));
    }

    #[test]
    fn removed_pupil_who_never_returned_keeps_the_result() {
        let (j, l, _, old, w) = started(LessonMode::Named);
        j.remove_participant(&old.id).unwrap();
        j.end_lesson(&l.id, 3000).unwrap();
        let r = crate::history::work_results(&j, &w.id).unwrap();
        assert_eq!((r.rows.len(), r.absent.len()), (1, 0));
    }
}
