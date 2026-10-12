# Этап 5. «Развёрнутый ответ» и проверка учителем — план реализации

> **For Claude:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task.

**Goal:** Тип вопроса «Развёрнутый ответ»: ученик пишет текст; учитель на пульте и в журнале проверяет ответы (балл от 0 до максимума, необязательный комментарий). Пока проверено не всё, работа и оценка помечены «не проверено»; после проверки ученик видит итог.

**Architecture:** Ответ — `Answer::Text` (до 5000 символов). Оценка учителя хранится рядом с ответом в журнале (миграция: `answers.manual_score`, `answers.comment`, `answers.reviewed_at`). Балл попытки = автопроверка + оценки учителя; пересчитывается при каждой оценке. «Не проверено» вычисляется: есть ответ на развёрнутый вопрос без `manual_score`. Пустой ответ на развёрнутый вопрос — 0 баллов без проверки.

**Tech Stack:** Rust (rusqlite, миграции журнала), React, Preact.

**Зависит от:** этапы 1–4 (`Answer`, `QuestionInput.tsx`, разбор с `given`).

---

## Перед началом

- Миграции журнала — массив `MIGRATIONS` в `apps/desktop/src-tauri/src/journal.rs` (≈ строка 13). Последние: `assignees`, `join_code` у работ. **Только добавлять** элементы в конец; существующие не менять.
- Событие для телефонов — `RoomEvent` (`room.rs`); окно учителя обновляется событием `lesson-changed` (`room.notify_teacher()`); журнал — командой при открытии.

## Решения

| Вопрос | Решение |
|---|---|
| Балл за развёрнутый | от 0 до `points`, шаг 0,5 (как баллы вопроса). |
| Оценка пустого ответа | автоматически 0, проверки не требует. |
| «Не проверено» | `pending_review`: у попытки есть непустой ответ на `essay` без `manual_score`. |
| Оценка работы, пока не проверено | считается по текущему баллу и показывается с пометкой «не проверено» (учителю) / «ждёт проверки» (ученику). |
| Результат ученику | по политике работы, как сейчас; если `pending_review` — экран результата показывает «Развёрнутые ответы ещё проверяются» вместо оценки; после проверки — обновляется сам. |
| Изменить оценку | можно в любой момент (журнал, пульт); пересчёт. |

---

### Task 1: Тип вопроса и ответ (Rust)

**Files:** `apps/desktop/src-tauri/src/works.rs`

- `QUESTION_KINDS` += `"essay"`. `EssayData { max_length: Option<u32> }` (по умолчанию 2000, верхняя граница 5000).
- Проверка теста: только «нет текста вопроса» и баллы.
- `check_answer`: `("essay", Answer::Text(t))` — длина ≤ `max_length`, иначе «Слишком длинный ответ».
- `grade_question` для `essay` возвращает **0** (автопроверки нет; балл учителя добавляется отдельно — Task 3).
- Тесты: валидация, форма ответа, длина.

Коммит «Развёрнутый ответ: тип и форма ответа».

---

### Task 2: Миграция журнала и оценка учителя

**Files:** `apps/desktop/src-tauri/src/journal.rs` (миграция), `apps/desktop/src-tauri/src/works.rs`.

**Миграция** (новый элемент в конец `MIGRATIONS`):

```sql
ALTER TABLE answers ADD COLUMN manual_score REAL;
ALTER TABLE answers ADD COLUMN comment TEXT;
ALTER TABLE answers ADD COLUMN reviewed_at INTEGER;
```

Тест миграций в `journal.rs` (≈ строка 409, `assert_eq!(version as usize, MIGRATIONS.len())`) пройдёт сам; добавить тест: старый журнал (версия до миграции) открывается, колонки появляются.

**Оценка:**

```rust
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    pub score: f64,
    pub comment: Option<String>,
    pub reviewed_at: u64,
}

impl Journal {
    /// Оценки учителя по попытке: id вопроса → оценка.
    pub fn reviews(&self, attempt_id: &str) -> AppResult<HashMap<String, Review>>;

    /// Учитель ставит (или снимает — score None) балл за развёрнутый ответ. Пересчитывает балл попытки.
    pub fn review_answer(&self, work: &Work, attempt: &Attempt, question_id: &str,
                         score: Option<f64>, comment: Option<&str>, now: u64) -> AppResult<f64>;
}
```

`review_answer`:
1. Вопрос существует и имеет тип `essay`, иначе ошибка «Этот вопрос проверяется автоматически».
2. `score` в `[0, points]` и кратен 0,5, иначе «Балл — от 0 до N».
3. Попытка не `in_progress` («Ученик ещё пишет работу»).
4. Ответ должен существовать (непустой) — «Ученик не ответил на этот вопрос».
5. `UPDATE answers SET manual_score, comment, reviewed_at`.
6. Пересчёт: `score = grade(doc, answers) + Σ manual_score`; `UPDATE attempts SET score`. Вернуть новый балл.

**Мьютекс!** Шаги 5 и 6 — отдельными вызовами `self.conn()`, значения считать заранее (см. «Перед началом» этапа 1).

`finish_attempt` (сдача/закрытие) — тоже `+ Σ manual_score` (на случай повторного закрытия), функция `attempt_score(doc, attempt_id)` — общая.

`pending_review(&self, work: &Work, attempt_id) -> AppResult<bool>` — есть ли непроверенные.

Тесты: оценка в границах; пересчёт балла попытки (авто 1 + развёрнутый 1,5 = 2,5); снятие оценки; ошибки по каждому пункту; `pending_review` до и после.

Коммит «Журнал: оценка учителя за развёрнутый ответ».

---

### Task 3: «Не проверено» везде, где показывается результат

**Files:** `works.rs` (`AttemptProgress`), `reports.rs`, `history.rs`, `room.rs` (`StudentWork`), `server.rs`, `packages/shared/src/index.ts`.

- `AttemptProgress.pending_review: bool` (пульт); `WorkSummary` в журнале — `pending: u32` (сколько работ ждут проверки).
- `AttemptReport.pending_review: bool`; `QuestionReport.review: Option<Review>`, `earned` для `essay` = `review.score` или 0; `is_correct` для `essay` = `review.score == points`; новое поле `QuestionReport.pending: bool`.
- `ResultRow.pending_review: bool`; `export_xlsx`: столбец «Статус» — «не проверено» вместо «сдано», если `pending_review`; оценка в ячейке — число, ячейка курсивом (формат `rust_xlsxwriter::Format::new().set_italic()`).
- `StudentWork.pending_review: bool` (телефон).
- `question_stats` для `essay`: `answered`, `correct` = получили полный балл, новые поля `QuestionStat.reviewed: u32`, `avg_score: Option<f64>`.
- TS-зеркала всех полей.

Тесты: `attempt_report` с непроверенным и проверенным ответом; `work_results` → `pending_review`; Excel — статус «не проверено» (по образцу существующего теста xlsx через `zip`).

Коммит «Отметка «не проверено» в разборе, журнале и Excel».

---

### Task 4: Команды для окна учителя

**Files:** `apps/desktop/src-tauri/src/lib.rs`, `apps/desktop/src/api.ts`.

```rust
/// Очередь проверки: развёрнутые ответы работы — по вопросам, ученики по алфавиту.
#[tauri::command]
fn review_queue(j: State<Arc<journal::Journal>>, work_id: String) -> AppResult<Vec<reports::ReviewItem>>;

#[tauri::command]
fn review_answer(j, room, work_id: String, participant_id: String, question_id: String,
                 score: Option<f64>, comment: Option<String>) -> AppResult<()>;
// после записи: room.broadcast(RoomEvent::ResultsReleased) — телефоны перечитают результат; окно учителя — lesson-changed
```

`ReviewItem { participant_id, name, question_id, number, question_text, points, answer, review: Option<Review> }` — в `reports.rs`, сортировка: по номеру вопроса, затем по имени (`sort_key`).

Зарегистрировать в `invoke_handler`. `api.ts`: `reviewQueue(workId)`, `reviewAnswer(...)`. `devMock.ts` — заглушки (пустая очередь; `review_answer` — no-op).

Тест (`reports.rs`): очередь из двух учеников и двух вопросов в правильном порядке.

Коммит «Команды проверки развёрнутых ответов».

---

### Task 5: Окно «Проверка» (учитель)

**Files:** Create `apps/desktop/src/components/ReviewDialog.tsx`; Modify `apps/desktop/src/screens/Lesson.tsx` (`WorkBar`), `apps/desktop/src/screens/History.tsx`, `apps/desktop/src/components/AttemptDetail.tsx`, `style.css`.

**`ReviewDialog({ workId, onClose })`** — большое окно (`.sheet`):
- Слева — список «Вопрос N · ученик» с отметкой ✓ проверено / • ждёт; сверху счётчик «Проверено 8 из 25».
- Справа — текст вопроса (`MathText`), баллы вопроса, ответ ученика (текст с переносами, `white-space: pre-wrap`), поле «Балл» (число, шаг 0,5, от 0 до max) с кнопками быстрых значений `0 · ½ · … · max` (до 6 кнопок, иначе только поле), поле «Комментарий (увидит ученик)».
- Кнопки: «Сохранить и дальше» (Enter) — к следующему непроверенному; «Назад»/«Дальше» без сохранения; Esc — закрыть.
- Ученики в очереди идут подряд по одному вопросу (удобно сравнивать ответы на один вопрос).

**Входы:**
- `WorkBar` (пульт): если в работе есть развёрнутые вопросы — кнопка «Проверить · N» (N — непроверенные: `entries` с `progress.pendingReview`) — открывает окно; активна, когда есть сдавшие.
- Журнал (`History.tsx`, просмотр работы): кнопка «Проверить развёрнутые ответы · N».
- `AttemptDetail`: у развёрнутого вопроса — ответ ученика и строка «Балл [ ] из N · комментарий» с сохранением на месте.
- В строке ученика на пульте — оценка курсивом и «не проверено» вместо обычной оценки.

**Проверка:** devserver (`demo_test()` + вопрос `essay`), ученик отвечает и сдаёт; в браузере окно учителя на заглушке недостаточно — проверить в программе (`pnpm dev`) с телефоном-браузером: проверка, пересчёт, ученик видит обновлённый результат без перезагрузки. Коммит «Окно проверки развёрнутых ответов».

---

### Task 6: Телефон

**Files:** `apps/student/src/QuestionInput.tsx`, `apps/student/src/Finished.tsx`, `apps/student/src/reportImage.ts`, `apps/student/src/style.css`.

- Ввод: `<textarea class="essay-input">` (минимум 6 строк, растёт; `font-size ≥ 16px`), счётчик «123 / 2000». Отправка — как краткий ответ (периодически и при уходе с вопроса). Подсказка: «Напишите развёрнутый ответ».
- После сдачи: если `work.pendingReview` — «Работа сдана. Развёрнутые ответы проверит учитель — результат появится здесь». Когда учитель проверит, событие `results_released` → состояние перечитывается → `Finished` перезапрашивает результат: в `useEffect` зависимостей добавить `work.pendingReview`.
- Разбор: ответ ученика (текст), «Оценка учителя: 1,5 из 2», комментарий курсивом. JPG — то же.

Коммит «Телефон: развёрнутый ответ и результат после проверки».

---

### Task 7: Конструктор, предпросмотр, быстрый ввод

- Модель: `newQuestion("essay")` (`data: { maxLength: 2000 }`), `changeType` (текст/картинка/баллы; варианты теряются — показать предупреждение в редакторе не нужно, есть отмена (этап 6)), `questionIssues`.
- Редактор: подпись «Ответ ученик напишет сам. Проверяете вы — на пульте или в журнале». Поле «Не длиннее … символов» (500 / 1000 / 2000 / 5000 — выпадающий список).
- Предпросмотр: поле `textarea`.
- Быстрый ввод: блок без вариантов со строкой `Ответ: развёрнутый` → `essay` + тест.
- Тип в `QUESTION_TYPES`: «Развёрнутый ответ».

Коммит «Конструктор: развёрнутый ответ».

---

### Task 8: Итог этапа

Сквозная проверка: тест из всех типов; два «телефона»; учитель проверяет одного; Excel показывает «не проверено» у второго. Финальные команды; `docs/CONSTRUCTOR.md` — этап 5 «Сделано». Коммит «Этап 5 конструктора: развёрнутый ответ и проверка».
