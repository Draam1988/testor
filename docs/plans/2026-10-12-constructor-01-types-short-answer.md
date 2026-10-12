# Этап 1. Основа типов вопросов, «Краткий ответ», «Верно / неверно» — план реализации

> **For Claude:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task.

**Goal:** Тип вопроса выбирается выпадающим списком; добавляются типы «Верно / неверно» и «Краткий ответ» (число или слово, терпимое сравнение `0,5` = `0.5` = `1/2`), и всё приложение — проверка, телефон, разбор, пульт — понимает ответ любого вида.

**Architecture:** Ответ ученика становится типом `Answer` (JSON: список id | текст | словарь) и хранится в существующей колонке журнала `answers.option_ids` — старые записи (списки id) читаются без миграции. Настройки нового типа лежат в существующем поле `data` вопроса файла `.test` (схема файла не меняется). Проверка ответов — только в Rust (`answer_check.rs` + `works::grade_question`); телефон получает вопросы без правильных ответов.

**Tech Stack:** Rust (Tauri 2, rusqlite, serde, axum), React 19 + TS (окно учителя), Preact + TS (телефон), vitest, cargo test.

**Общий обзор этапов:** `docs/CONSTRUCTOR.md`. Этот этап — фундамент для этапов 3–5.

---

## Перед началом — как устроен проект (прочитать обязательно)

- Монорепозиторий pnpm: `apps/desktop` (окно учителя, React; Rust в `apps/desktop/src-tauri`), `apps/student` (сайт ученика, Preact), `packages/shared` (общие TS-типы, `packages/shared/src/index.ts`).
- Rust-типы зеркалируются в TS вручную; serde везде `rename_all = "camelCase"`.
- Язык интерфейса, комментариев и сообщений об ошибках — **русский**. Комментарии в коде — по-русски, коротко, в стиле окружающего кода.
- Команды (из корня репозитория `~/Desktop/Тестор`):
  - Rust-тесты: `cd apps/desktop/src-tauri && cargo test` (≈55 тестов, < 1 с после сборки).
  - Clippy: `cd apps/desktop/src-tauri && cargo clippy --all-targets --features devserver` — должно быть **0 предупреждений**.
  - TS-тесты окна учителя: `pnpm --filter @testor/desktop test` (vitest).
  - Проверка типов: `pnpm -r typecheck`.
  - Сборка сайта ученика: `pnpm --filter @testor/student build`.
- **Если учитель держит запущенным `pnpm dev`**, `cargo test` может написать «Blocking waiting for file lock» — это ожидание, а не зависание; если оно длится больше минуты, попросите остановить `pnpm dev`. Запуск с отдельной папкой сборки: `CARGO_TARGET_DIR=/tmp/testor-target cargo test`.
- **Ловушка мьютекса:** `Journal::conn()` берёт `Mutex` соединения. Нельзя вызывать другой метод `Journal` внутри `params![...]` или пока жив результат `self.conn()` — программа зависнет навсегда (такой баг уже был). Сначала посчитать значение в переменную, потом `self.conn().execute(...)`.
- Коммиты: сообщение по-русски, в конце строка `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>` (через пустую строку).

## Решения, принятые для этапа

| Вопрос | Решение |
|---|---|
| Где хранить ответ ученика | Колонка `answers.option_ids` (TEXT, JSON). Теперь там `Answer`: `["a","b"]` (выбор), `"0,5"` (текст), `{"k":"v"}` (словарь — этапы 3–4). Миграция не нужна. |
| Где настройки краткого ответа | `question.data = { "answers": ["0,5","1/2"], "numeric": false, "tolerance": null }`, `options = []`. |
| «Верно / неверно» | Тип `truefalse`: ровно 2 варианта «Верно», «Неверно», ровно один верный. Проверка как у «один ответ». |
| Сравнение текста | обрезка, нижний регистр, `ё→е`, схлопывание пробелов, без точки в конце. |
| Сравнение чисел | если и ответ, и верная запись — числа: сравнение чисел (`0,5`=`0.5`=`,5`=`1/2`; `1 1/2`; `−3`; `1 000`); допуск `tolerance` (по умолчанию только погрешность 1e-9). Флаг `numeric`: ответ обязан быть числом. |
| Длина текстового ответа | не больше 200 символов (иначе ошибка «Слишком длинный ответ»). |
| Клавиатура на телефоне | обычная (`inputMode="text"`): у цифровых клавиатур iOS нет «/» и «−». |
| Отправка текста с телефона | ответ кладётся в очередь сразу (переживает перезагрузку), отправляется периодической отправкой (раз в 2 с) и при переходе между вопросами / сдаче — не на каждую букву. |

---

### Task 1: Тип `Answer` (Rust)

**Files:**
- Create: `apps/desktop/src-tauri/src/answer.rs`
- Modify: `apps/desktop/src-tauri/src/lib.rs` (объявление модуля — рядом с остальными `mod`)

**Step 1: Write the failing test** — создать `answer.rs` только с тестами и пустым `enum`, чтобы тесты не компилировались:

```rust
//! Ответ ученика на вопрос. Форма зависит от типа вопроса; в журнале хранится как JSON.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_forms() {
        let parse = |s: &str| serde_json::from_str::<Answer>(s).unwrap();
        assert_eq!(parse(r#"["a","b"]"#), Answer::Choice(vec!["a".into(), "b".into()]));
        assert_eq!(parse(r#""0,5""#), Answer::Text("0,5".into()));
        assert_eq!(parse(r#"{"l1":"r2"}"#), Answer::Map(BTreeMap::from([("l1".into(), "r2".into())])));
        // Старые записи журнала — списки id — читаются как выбор.
        assert_eq!(parse("[]"), Answer::Choice(vec![]));
        assert_eq!(serde_json::to_string(&Answer::Text("x".into())).unwrap(), r#""x""#);
    }

    #[test]
    fn emptiness() {
        assert!(Answer::Choice(vec![]).is_empty());
        assert!(Answer::Text("  ".into()).is_empty());
        assert!(Answer::Map(BTreeMap::from([("a".into(), " ".into())])).is_empty());
        assert!(!Answer::Text("0".into()).is_empty());
        assert_eq!(Answer::Text("x".into()).choice(), &[] as &[String]);
        assert_eq!(Answer::Choice(vec!["a".into()]).text(), "");
    }
}
```

В `lib.rs` добавить `mod answer;` (там же, где `mod works;` и др.; посмотреть, публичные ли модули — сделать так же).

**Step 2: Run test to verify it fails**

Run: `cd apps/desktop/src-tauri && cargo test answer::`
Expected: ошибка компиляции «cannot find type `Answer`».

**Step 3: Write minimal implementation** — над `#[cfg(test)]`:

```rust
/// Ответ ученика.
/// - список id — выбор вариантов (один / несколько / верно-неверно); на этапе 3 — порядок элементов;
/// - текст — краткий ответ (на этапе 5 — развёрнутый);
/// - словарь — этапы 3–4: соответствие (левый → правый), пропуски (пропуск → ответ).
/// Старые записи журнала (списки id) читаются без миграции.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(untagged)]
pub enum Answer {
    Choice(Vec<String>),
    Text(String),
    Map(BTreeMap<String, String>),
}

impl Answer {
    /// Ответ снят: ничего не выбрано, пустой текст, все пропуски пустые.
    pub fn is_empty(&self) -> bool {
        match self {
            Self::Choice(ids) => ids.is_empty(),
            Self::Text(t) => t.trim().is_empty(),
            Self::Map(m) => m.values().all(|v| v.trim().is_empty()),
        }
    }

    /// Выбранные id (пусто для других форм ответа).
    pub fn choice(&self) -> &[String] {
        match self {
            Self::Choice(ids) => ids,
            _ => &[],
        }
    }

    /// Текст ответа (пусто для других форм).
    pub fn text(&self) -> &str {
        match self {
            Self::Text(t) => t,
            _ => "",
        }
    }
}
```

**Step 4: Run test to verify it passes**

Run: `cargo test answer::`
Expected: `2 passed`.

**Step 5: Commit**

```bash
git add apps/desktop/src-tauri/src/answer.rs apps/desktop/src-tauri/src/lib.rs
git commit -m "Тип ответа ученика: выбор, текст или словарь"
```

---

### Task 2: Сравнение текстовых ответов (Rust)

**Files:**
- Create: `apps/desktop/src-tauri/src/answer_check.rs`
- Modify: `apps/desktop/src-tauri/src/lib.rs` (`mod answer_check;`)

**Step 1: Write the failing tests**

```rust
//! Сравнение текстовых ответов: «0,5» = «0.5» = «1/2», регистр и ё/е не важны.

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn numbers_in_any_notation() {
        for (text, value) in [
            ("0,5", 0.5), ("0.5", 0.5), (",5", 0.5), (" 5. ", 5.0), ("1/2", 0.5), ("1 / 2", 0.5),
            ("1 1/2", 1.5), ("-3", -3.0), ("−3", -3.0), ("– 2,5", -2.5), ("1 000", 1000.0), ("12", 12.0),
        ] {
            assert_eq!(parse_number(text), Some(value), "{text}");
        }
        for text in ["", "abc", "1/0", "1.2.3", "1 2", "1/2/3", "--1", "1e5", "."] {
            assert_eq!(parse_number(text), None, "{text}");
        }
    }

    #[test]
    fn text_normalization() {
        assert_eq!(normalize_text("  Ёлка   зелёная. "), "елка зеленая");
        assert_eq!(normalize_text("ПАРИЖ"), "париж");
    }

    #[test]
    fn matching() {
        let accepted = s(&["0,5", "половина"]);
        assert!(text_answer_matches("1/2", &accepted, false, None));
        assert!(text_answer_matches(" Половина ", &accepted, false, None));
        assert!(!text_answer_matches("0,25", &accepted, false, None));
        assert!(!text_answer_matches("", &accepted, false, None));
        // numeric: ответ обязан быть числом
        assert!(!text_answer_matches("половина", &s(&["0,5"]), true, None));
        // допуск
        assert!(text_answer_matches("3,14", &s(&["3.14159"]), true, Some(0.01)));
        assert!(!text_answer_matches("3,1", &s(&["3.14159"]), true, Some(0.01)));
        // без допуска 1/3 ≠ 0,33
        assert!(!text_answer_matches("0,33", &s(&["1/3"]), true, None));
        // пустые записи в списке верных игнорируются
        assert!(!text_answer_matches("", &s(&[""]), false, None));
    }
}
```

**Step 2: Run** `cargo test answer_check::` → Expected: ошибки компиляции (функций нет).

**Step 3: Implementation** (над тестами):

```rust
/// Запас на погрешность вычислений: 1/3 и 0,333… без допуска не равны.
const EPS: f64 = 1e-9;

/// Текст для сравнения: без лишних пробелов, нижний регистр, ё → е, без точки в конце.
pub fn normalize_text(s: &str) -> String {
    let lower = s.to_lowercase().replace('ё', "е");
    let collapsed = lower.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed.trim_end_matches('.').trim_end().to_string()
}

/// Число из записи ученика: «0,5», «0.5», «,5», «-3», «−3», «1/2», «1 1/2», «1 000».
pub fn parse_number(s: &str) -> Option<f64> {
    let s = s.trim().replace(['−', '–', '—'], "-").replace(',', ".");
    // «1 / 2» → «1/2»; смешанное «1 1/2» сохраняет пробел перед целой частью дроби.
    let s = s.split('/').map(str::trim).collect::<Vec<_>>().join("/");
    let (negative, body) = match s.strip_prefix('-') {
        Some(rest) => (true, rest.trim_start()),
        None => (false, s.as_str()),
    };
    let value = parse_unsigned(body)?;
    Some(if negative { -value } else { value })
}

fn parse_unsigned(s: &str) -> Option<f64> {
    let parts: Vec<&str> = s.split_whitespace().collect();
    let digits = |p: &str| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit());
    match parts.as_slice() {
        [one] => parse_simple(one),
        // Смешанное число «1 1/2».
        [whole, frac] if frac.contains('/') && digits(whole) => Some(parse_decimal(whole)? + parse_fraction(frac)?),
        // Разряды «1 000 000».
        [first, rest @ ..] if digits(first) && first.len() <= 3 && rest.iter().all(|p| p.len() == 3 && digits(p)) => {
            parts.concat().parse().ok()
        }
        _ => None,
    }
}

fn parse_simple(s: &str) -> Option<f64> {
    if s.contains('/') {
        parse_fraction(s)
    } else {
        parse_decimal(s)
    }
}

fn parse_fraction(s: &str) -> Option<f64> {
    let (a, b) = s.split_once('/')?;
    let (a, b) = (parse_decimal(a)?, parse_decimal(b)?);
    (b != 0.0).then(|| a / b)
}

/// Десятичная запись без знака: «12», «0.5», «.5», «5.».
fn parse_decimal(s: &str) -> Option<f64> {
    let ok = s.chars().any(|c| c.is_ascii_digit())
        && s.chars().all(|c| c.is_ascii_digit() || c == '.')
        && s.matches('.').count() <= 1;
    if ok {
        s.parse().ok()
    } else {
        None
    }
}

pub fn numbers_equal(a: f64, b: f64, tolerance: Option<f64>) -> bool {
    (a - b).abs() <= tolerance.unwrap_or(0.0).abs() + EPS
}

/// Подходит ли ответ ученика к одной из верных записей учителя.
/// Если обе записи — числа, сравниваются числа; иначе (кроме `numeric`) — нормализованный текст.
pub fn text_answer_matches(given: &str, accepted: &[String], numeric: bool, tolerance: Option<f64>) -> bool {
    let given_number = parse_number(given);
    let given_text = normalize_text(given);
    if given_text.is_empty() {
        return false;
    }
    accepted.iter().filter(|a| !a.trim().is_empty()).any(|a| match (given_number, parse_number(a)) {
        (Some(g), Some(x)) => numbers_equal(g, x, tolerance),
        _ if numeric => false,
        _ => given_text == normalize_text(a),
    })
}
```

Примечание: строка `"1/2/3"` после `split('/')`/`join` остаётся `1/2/3`, `split_once` даёт `("1","2/3")`, `parse_decimal("2/3")` → None. `"--1"`: после `strip_prefix` остаётся `-1` → `parse_decimal` → None. `"1e5"` → None (буква). Если какой-то случай из теста не проходит — поправить реализацию, а не тест.

**Step 4: Run** `cargo test answer_check::` → Expected: `3 passed`.

**Step 5: Commit** — `git commit -m "Сравнение кратких ответов: числа в любой записи и текст без учёта регистра"`.

---

### Task 3: Проверка ответа и теста по типам (Rust, `works.rs`)

**Files:**
- Modify: `apps/desktop/src-tauri/src/works.rs` — `grade_question`, `grade`, `validate_test`, `question_problem` (≈ строки 250–300), тестовый модуль (`sample_doc`, тест `grade_question`).
- Modify: `apps/desktop/src-tauri/src/test_file.rs:46` — комментарий у поля `kind`: `/// "single" | "multiple" | "truefalse" | "short"; новые типы — без смены схемы.`

**Step 1: Write the failing tests** — в `mod tests` файла `works.rs`:

```rust
    /// Тест из `sample_doc` плюс краткий ответ q3 и «верно / неверно» q4.
    pub fn sample_doc_all_types() -> TestDoc {
        let mut doc = sample_doc();
        let opt = |id: &str, text: &str, correct: bool| AnswerOption { id: id.into(), text: text.into(), image_id: None, correct };
        doc.questions.push(Question {
            id: "q3".into(),
            kind: "short".into(),
            text: "1/4 + 1/4 = ?".into(),
            image_id: None,
            points: 1.0,
            data: serde_json::json!({ "answers": ["0,5", "половина"], "numeric": false }),
            options: vec![],
        });
        doc.questions.push(Question {
            id: "q4".into(),
            kind: "truefalse".into(),
            text: "1/2 > 1/3".into(),
            image_id: None,
            points: 1.0,
            data: serde_json::json!({}),
            options: vec![opt("t", "Верно", true), opt("f", "Неверно", false)],
        });
        doc
    }

    pub fn pick(v: &[&str]) -> Answer {
        Answer::Choice(v.iter().map(|s| s.to_string()).collect())
    }

    #[test]
    fn grading_by_type() {
        let doc = sample_doc_all_types();
        let (q3, q4) = (&doc.questions[2], &doc.questions[3]);
        assert_eq!(grade_question(q3, &Answer::Text("1/2".into())), 1.0);
        assert_eq!(grade_question(q3, &Answer::Text("Половина".into())), 1.0);
        assert_eq!(grade_question(q3, &Answer::Text("0,25".into())), 0.0);
        assert_eq!(grade_question(q3, &pick(&["a"])), 0.0, "выбор вместо текста — неверно");
        assert_eq!(grade_question(q4, &pick(&["t"])), 1.0);
        assert_eq!(grade_question(q4, &pick(&["f"])), 0.0);
    }

    #[test]
    fn validation_by_type() {
        assert!(validate_test(&sample_doc_all_types()).is_ok());
        let broken = |f: &dyn Fn(&mut TestDoc)| {
            let mut d = sample_doc_all_types();
            f(&mut d);
            validate_test(&d).unwrap_err().to_string()
        };
        assert!(broken(&|d| d.questions[2].data = serde_json::json!({ "answers": ["  "] })).contains("не указан верный ответ"));
        assert!(broken(&|d| d.questions[2].data = serde_json::json!({ "answers": ["abc"], "numeric": true }))
            .contains("не числом"));
        assert!(broken(&|d| d.questions[3].options.pop().map(|_| ()).unwrap()).contains("ровно два"));
        assert!(broken(&|d| d.questions[3].options[1].correct = true).contains("один правильный"));
        assert!(broken(&|d| d.questions[0].kind = "matching".into()).contains("неизвестный тип"));
    }
```

Также поправить существующий тест на `grade_question` (около `works.rs:833`): заменить `&ids(&[...])` на `&pick(&[...])`, а `&[]` — на `&pick(&[])`. Добавить `use crate::answer::Answer;` в `mod tests`, если не виден через `super::*`.

**Step 2: Run** `cargo test works::` → Expected: ошибки компиляции (`grade_question` принимает `&[String]`).

**Step 3: Implementation**

В начале `works.rs`:

```rust
use crate::answer::Answer;
use crate::answer_check::{parse_number, text_answer_matches};
```

Рядом с `validate_test`:

```rust
/// Типы вопросов, которые знает эта версия программы.
pub const QUESTION_KINDS: &[&str] = &["single", "multiple", "truefalse", "short"];

/// Настройки краткого ответа (`data` вопроса типа "short").
#[derive(Deserialize, Default, Debug, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct ShortData {
    /// Верные записи ответа: «0,5», «1/2», «половина».
    pub answers: Vec<String>,
    /// Ответ обязан быть числом.
    pub numeric: bool,
    /// Допуск для числа: |ответ − верный| ≤ tolerance.
    pub tolerance: Option<f64>,
}

impl ShortData {
    pub fn of(q: &Question) -> Self {
        serde_json::from_value(q.data.clone()).unwrap_or_default()
    }
}
```

`question_problem` переписать так (сообщения существующих проверок сохранить дословно — их проверяют тесты):

```rust
fn question_problem(q: &Question) -> Option<&'static str> {
    if !QUESTION_KINDS.contains(&q.kind.as_str()) {
        return Some("неизвестный тип вопроса — обновите Тестор");
    }
    if q.text.trim().is_empty() && q.image_id.is_none() {
        return Some("нет текста вопроса");
    }
    let problem = match q.kind.as_str() {
        "short" => short_problem(&ShortData::of(q)),
        _ => choice_problem(q),
    };
    if problem.is_some() {
        problem
    } else if q.points <= 0.0 || !q.points.is_finite() {
        Some("баллы должны быть больше нуля")
    } else {
        None
    }
}

fn short_problem(d: &ShortData) -> Option<&'static str> {
    let filled: Vec<&String> = d.answers.iter().filter(|a| !a.trim().is_empty()).collect();
    if filled.is_empty() {
        Some("не указан верный ответ")
    } else if d.numeric && filled.iter().any(|a| parse_number(a).is_none()) {
        Some("числовой ответ записан не числом")
    } else {
        None
    }
}

/// Вопросы с вариантами: один ответ, несколько ответов, верно / неверно.
fn choice_problem(q: &Question) -> Option<&'static str> {
    let correct = q.options.iter().filter(|o| o.correct).count();
    if q.kind == "truefalse" && q.options.len() != 2 {
        Some("у «верно / неверно» должно быть ровно два варианта")
    } else if q.options.len() < 2 {
        Some("нужно минимум 2 варианта ответа")
    } else if q.options.iter().any(|o| o.text.trim().is_empty() && o.image_id.is_none()) {
        Some("есть пустой вариант ответа")
    } else if correct == 0 {
        Some("не отмечен правильный ответ")
    } else if q.kind == "truefalse" && correct > 1 {
        Some("отметьте один правильный вариант")
    } else if q.kind == "single" && correct > 1 {
        Some("отмечено несколько правильных, а тип — «один ответ»")
    } else {
        None
    }
}
```

Проверка ответа:

```rust
/// Баллы за вопрос: всё или ничего.
pub fn grade_question(q: &Question, answer: &Answer) -> f64 {
    let right = match q.kind.as_str() {
        "short" => {
            let d = ShortData::of(q);
            text_answer_matches(answer.text(), &d.answers, d.numeric, d.tolerance)
        }
        _ => {
            // Выбор: выбранные варианты точно совпадают с правильными.
            let correct: HashSet<&str> = q.options.iter().filter(|o| o.correct).map(|o| o.id.as_str()).collect();
            let chosen: HashSet<&str> = answer.choice().iter().map(String::as_str).collect();
            !chosen.is_empty() && chosen == correct
        }
    };
    if right {
        q.points
    } else {
        0.0
    }
}

pub fn grade(doc: &TestDoc, answers: &HashMap<String, Answer>) -> f64 {
    doc.questions.iter().map(|q| answers.get(&q.id).map_or(0.0, |a| grade_question(q, a))).sum()
}
```

**Step 4: Run** `cargo test` — модуль `works` пройдёт, но **остальные места не скомпилируются** (`reports.rs`, `server.rs`, `answers()`): это нормально, чинится в Task 4–6. Чтобы проверить сейчас только эту задачу, временно можно пропустить; переходите к Task 4 и проверяйте вместе.

**Step 5:** коммит — после Task 4 (иначе дерево не собирается).

---

### Task 4: Сохранение ответа любого вида (Rust, `works.rs`)

**Files:**
- Modify: `apps/desktop/src-tauri/src/works.rs` — `answers()` (≈ строка 617), `save_answer()` (≈ 630), тесты, вызывающие `save_answer`.

**Step 1: Write the failing test** (в `mod tests`):

```rust
    /// Урок + работа по `sample_doc_all_types`.
    pub fn setup_all_types(settings: WorkSettings) -> (Journal, Work, String) {
        let j = Journal::in_memory().unwrap();
        let l = j.start_lesson(LessonMode::Open, None, 1_000).unwrap();
        let p = j
            .join_lesson(&JoinRequest { lesson_id: l.id.clone(), student_id: None, name: Some("Иванов Иван".into()), code: Some(l.join_code.clone()) }, 1_000)
            .unwrap()
            .participant;
        let w = j.start_work(&l.id, &sample_doc_all_types(), None, &settings, None, 10_000).unwrap();
        (j, w, p.id)
    }

    #[test]
    fn text_answers_are_saved_and_graded() {
        let (j, w, pid) = setup_all_types(WorkSettings::default());
        let a = j.open_attempt(&w, &pid, 11_000).unwrap();
        j.save_answer(&w, &a, "q3", &Answer::Text("1/2".into()), 12_000).unwrap();
        j.save_answer(&w, &a, "q4", &pick(&["t"]), 12_000).unwrap();
        assert_eq!(j.answers(&a.id).unwrap()["q3"], Answer::Text("1/2".into()));
        // форма ответа должна соответствовать типу
        assert!(j.save_answer(&w, &a, "q3", &pick(&["a"]), 12_000).is_err());
        assert!(j.save_answer(&w, &a, "q1", &Answer::Text("a".into()), 12_000).is_err());
        assert!(j.save_answer(&w, &a, "q4", &pick(&["t", "f"]), 12_000).is_err());
        assert!(j.save_answer(&w, &a, "q3", &Answer::Text("9".repeat(201)), 12_000).is_err());
        // пустой текст снимает ответ
        j.save_answer(&w, &a, "q3", &Answer::Text(" ".into()), 12_500).unwrap();
        assert!(!j.answers(&a.id).unwrap().contains_key("q3"));
        j.save_answer(&w, &a, "q3", &Answer::Text("0.5".into()), 13_000).unwrap();
        assert_eq!(j.submit_attempt(&w, &a, 14_000).unwrap(), 2.0);
    }

    #[test]
    fn locked_text_answer() {
        let (j, w, pid) = setup_all_types(WorkSettings { lock_answers: true, ..Default::default() });
        let a = j.open_attempt(&w, &pid, 11_000).unwrap();
        assert_eq!(j.save_answer(&w, &a, "q3", &Answer::Text("".into()), 12_000).unwrap_err().to_string(), "Введите ответ");
        j.save_answer(&w, &a, "q3", &Answer::Text("1".into()), 12_000).unwrap();
        assert!(j.save_answer(&w, &a, "q3", &Answer::Text("2".into()), 12_000).is_err());
    }
```

Во всех существующих тестах (`works.rs`, `reports.rs`, `history.rs`, `room.rs` — найти `grep -rn "save_answer(" src`) заменить аргумент `&ids(&[...])` на `&pick(&[...])`. В `reports.rs`/`history.rs` добавить локальный помощник `pick` по образцу или импортировать (`use crate::works::tests::pick;` — для этого сделать `pick` `pub fn`). Сравнения `j.answers(..)["q1"] == ids(&["b"])` заменить на `Answer::Choice(ids(&["b"]))`.

**Step 2: Run** `cargo test` → Expected: ошибки компиляции на вызовах `save_answer`.

**Step 3: Implementation**

```rust
/// Самый длинный текстовый ответ (символов).
const MAX_TEXT_ANSWER: usize = 200;

    pub fn answers(&self, attempt_id: &str) -> AppResult<HashMap<String, Answer>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT question_id, option_ids FROM answers WHERE attempt_id = ?1")?;
        let rows = stmt.query_map(params![attempt_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut map = HashMap::new();
        for row in rows {
            // Колонка исторически называется option_ids; в ней JSON ответа любого вида.
            let (q, json) = row?;
            map.insert(q, serde_json::from_str(&json).unwrap_or(Answer::Choice(Vec::new())));
        }
        Ok(map)
    }
```

`save_answer`: параметр `option_ids: &[String]` → `answer: &Answer`. Блок проверок вариантов заменить вызовом `check_answer(q, answer)?;`. Ветку lock:

```rust
        if work.settings.lock_answers {
            if answer.is_empty() {
                let msg = if matches!(answer, Answer::Text(_)) { "Введите ответ" } else { "Выберите ответ" };
                return Err(AppError::new(msg));
            }
            // ... существующая проверка exists без изменений
        }

        if answer.is_empty() {
            // DELETE — как было
        } else {
            // INSERT ... как было, но значение — serde_json::to_string(answer)?
        }
```

Новая функция (рядом с `grade_question`):

```rust
/// Форма ответа соответствует типу вопроса и вариантам.
fn check_answer(q: &Question, answer: &Answer) -> AppResult<()> {
    match (q.kind.as_str(), answer) {
        ("short", Answer::Text(t)) if t.chars().count() > MAX_TEXT_ANSWER => Err(AppError::new("Слишком длинный ответ")),
        ("short", Answer::Text(_)) => Ok(()),
        ("single" | "multiple" | "truefalse", Answer::Choice(ids)) => {
            let unique: HashSet<&String> = ids.iter().collect();
            if unique.len() != ids.len() || !ids.iter().all(|id| q.options.iter().any(|o| &o.id == id)) {
                return Err(AppError::new("Нет такого варианта ответа"));
            }
            if q.kind != "multiple" && ids.len() > 1 {
                return Err(AppError::new("В этом вопросе можно выбрать только один ответ"));
            }
            Ok(())
        }
        _ => Err(AppError::new("Ответ не подходит к этому вопросу")),
    }
}
```

**Step 4: Run** `cargo test works::` → все тесты `works` проходят (другие модули могут ещё не собираться — тогда сразу Task 5–6 и проверка вместе).

**Step 5:** коммит — вместе с Task 6, когда весь крейт собирается.

---

### Task 5: Телефон получает вопрос без ответов и шлёт ответ любого вида (Rust, `server.rs`)

**Files:**
- Modify: `apps/desktop/src-tauri/src/server.rs` — `PublicQuestion` (≈ 220), `WorkPayload` (≈ 243), `work_open` (≈ 257), `AnswerRequest`/`work_answer` (≈ 300), тесты сервера (≈ 700–800).

**Step 1: Failing test** — в `mod tests` сервера по образцу существующего теста работы (найти тест, который делает `/api/work/open` и `/api/work/answer`): новый тест `short_answer_over_http`:
- запустить работу по `crate::works::tests::sample_doc_all_types()`;
- `POST /api/work/open` → в JSON вопрос `q3` имеет `"type":"short"`, `"options":[]`, `"data":{"numeric":false}` и **в ответе нигде нет строки `половина`** (`assert!(!body.to_string().contains("половина"))`);
- `POST /api/work/answer` с `{"questionId":"q3","answer":"1/2"}` → 200;
- старый формат `{"questionId":"q1","optionIds":["a"]}` → тоже 200 (совместимость с открытыми страницами);
- `POST /api/work/submit`, затем `GET /api/work/result` (работа с `results: Immediate` по умолчанию) → `score` = 2.

**Step 2: Run** `cargo test server::` → FAIL.

**Step 3: Implementation**

```rust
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

/// Что телефону можно знать о настройках вопроса.
fn public_data(q: &Question) -> serde_json::Value {
    match q.kind.as_str() {
        "short" => serde_json::json!({ "numeric": crate::works::ShortData::of(q).numeric }),
        _ => serde_json::json!({}),
    }
}
```

В `work_open` заполнить `data: public_data(q)`. `WorkPayload.answers: HashMap<String, Answer>`.

```rust
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AnswerRequest {
    question_id: String,
    /// Ответ любого вида; `optionIds` — прежнее имя поля (страница, открытая до обновления).
    #[serde(alias = "optionIds")]
    answer: Answer,
}
```

и `save_answer(..., &req.answer, ...)`. Импорты: `use crate::answer::Answer; use crate::test_file::Question;`.

**Step 4: Run** `cargo test server::` → PASS (после Task 6, если `reports.rs` ещё не собирается).

---

### Task 6: Разбор и сводка по вопросам (Rust, `reports.rs`)

**Files:**
- Modify: `apps/desktop/src-tauri/src/reports.rs`

**Step 1: Failing tests** (в `mod tests`):

```rust
    #[test]
    fn short_answer_report_and_stats() {
        let (j, w, pid) = crate::works::tests::setup_all_types(WorkSettings::default());
        let a = j.open_attempt(&w, &pid, 11_000).unwrap();
        j.save_answer(&w, &a, "q3", &Answer::Text("0,25".into()), 12_000).unwrap();
        j.submit_attempt(&w, &a, 13_000).unwrap();
        let a = j.attempt(&w.id, &pid).unwrap().unwrap();

        let hidden = attempt_report(&j, &w, &a, "Иванов", false).unwrap();
        let q3 = hidden.questions.iter().find(|q| q.id == "q3").unwrap();
        assert_eq!(q3.given, Some(Answer::Text("0,25".into())));
        assert!(q3.answered && !q3.is_correct);
        assert_eq!(q3.key, None, "правильный ответ скрыт");

        let full = attempt_report(&j, &w, &a, "Иванов", true).unwrap();
        let q3 = full.questions.iter().find(|q| q.id == "q3").unwrap();
        assert_eq!(q3.key, Some(serde_json::json!(["0,5", "половина"])));

        let stats = question_stats(&j, &w).unwrap();
        let s3 = stats.iter().find(|s| s.id == "q3").unwrap();
        assert_eq!(s3.wrong_answers, vec![WrongAnswer { text: "0,25".into(), count: 1 }]);
    }
```

(`setup_all_types` в `works::tests` сделать `pub fn`.)

**Step 2: Run** → FAIL.

**Step 3: Implementation**

В `QuestionReport` добавить поля:

```rust
    /// Ответ ученика как есть; None — без ответа.
    pub given: Option<Answer>,
    /// Верный ответ для типов без вариантов (краткий ответ — список допустимых записей).
    /// None — скрыт от ученика или у типа есть варианты (там правильность — в `options`).
    pub key: Option<serde_json::Value>,
```

В `attempt_report`:

```rust
            let given = answers.get(&q.id).filter(|a| !a.is_empty()).cloned();
            let empty = Answer::Choice(Vec::new());
            let earned = grade_question(q, given.as_ref().unwrap_or(&empty));
            let key = reveal_correct.then(|| answer_key(q)).flatten();
            // ... options: chosen = given.as_ref().is_some_and(|g| g.choice().contains(&o.id))
            // answered: given.is_some()
```

```rust
/// Верный ответ вопроса без вариантов — для разбора.
fn answer_key(q: &Question) -> Option<serde_json::Value> {
    match q.kind.as_str() {
        "short" => {
            let answers: Vec<String> = ShortData::of(q).answers.into_iter().filter(|a| !a.trim().is_empty()).collect();
            Some(serde_json::json!(answers))
        }
        _ => None,
    }
}
```

Сводка:

```rust
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WrongAnswer {
    /// Как написал первый ученик с таким ответом.
    pub text: String,
    pub count: u32,
}
```

В `QuestionStat` — поле `pub wrong_answers: Vec<WrongAnswer>` (самые частые неверные текстовые ответы, не больше 5; для вопросов с вариантами — пусто). В `question_stats`: `chosen_lists: Vec<&Answer>`; `correct` через `grade_question(q, c) > 0.0`; `options.chosen` через `c.choice().contains(&o.id)`; `wrong_answers`:

```rust
/// Самые частые неверные текстовые ответы: одинаковые после нормализации считаются вместе.
fn wrong_answers(q: &Question, answers: &[&Answer]) -> Vec<WrongAnswer> {
    if q.kind != "short" {
        return Vec::new();
    }
    let mut groups: Vec<(String, WrongAnswer)> = Vec::new();
    for a in answers.iter().filter(|a| grade_question(q, a) == 0.0) {
        let key = normalize_text(a.text());
        if key.is_empty() {
            continue;
        }
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, g)) => g.count += 1,
            None => groups.push((key, WrongAnswer { text: a.text().trim().to_string(), count: 1 })),
        }
    }
    let mut list: Vec<WrongAnswer> = groups.into_iter().map(|(_, g)| g).collect();
    list.sort_by(|a, b| b.count.cmp(&a.count));
    list.truncate(5);
    list
}
```

Импорты: `use crate::answer::Answer; use crate::answer_check::normalize_text; use crate::test_file::Question; use crate::works::ShortData;`.

**Step 4: Run** `cargo test` — **весь крейт** собирается, все тесты проходят (≈ 60). `cargo clippy --all-targets --features devserver` — 0 предупреждений.

**Step 5: Commit**

```bash
git add apps/desktop/src-tauri/src
git commit -m "Ответы любого вида: краткий ответ и «верно / неверно» в проверке, на телефоне и в разборе"
```

---

### Task 7: Общие TS-типы

**Files:**
- Modify: `packages/shared/src/index.ts`

**Step 1–3** (типы проверяются компилятором; отдельного теста нет):

```ts
/** Тип вопроса. */
export type QuestionType = "single" | "multiple" | "truefalse" | "short";

/** Подписи типов в выпадающем списке — в этом порядке. */
export const QUESTION_TYPES: { type: QuestionType; label: string }[] = [
  { type: "single", label: "Один ответ" },
  { type: "multiple", label: "Несколько ответов" },
  { type: "truefalse", label: "Верно / неверно" },
  { type: "short", label: "Краткий ответ" },
];

/** Настройки «краткого ответа» (Question.data). */
export interface ShortAnswerData {
  /** Верные записи: «0,5», «1/2», «половина». */
  answers: string[];
  /** Ответ обязан быть числом. */
  numeric: boolean;
  /** Допуск для числа; null — без допуска. */
  tolerance: number | null;
}

export function shortData(q: { data: Record<string, unknown> }): ShortAnswerData {
  const d = q.data;
  return {
    answers: Array.isArray(d.answers) ? d.answers.map(String) : [],
    numeric: d.numeric === true,
    tolerance: typeof d.tolerance === "number" ? d.tolerance : null,
  };
}

/** Ответ ученика: id вариантов | текст | словарь (соответствие, пропуски — следующие этапы). */
export type Answer = string[] | string | Record<string, string>;

export function answerIsEmpty(a: Answer | undefined | null): boolean {
  if (a == null) return true;
  if (Array.isArray(a)) return a.length === 0;
  if (typeof a === "string") return !a.trim();
  return Object.values(a).every((v) => !v.trim());
}

/** Выбранные варианты (пусто для текстовых ответов). */
export const answerChoice = (a: Answer | undefined | null): string[] => (Array.isArray(a) ? a : []);
/** Текст ответа (пусто для выбора). */
export const answerText = (a: Answer | undefined | null): string => (typeof a === "string" ? a : "");
```

Изменить:
- `PublicQuestion`: добавить `data: Record<string, unknown>;` (комментарий: «краткий ответ — { numeric }»).
- `WorkPayload.answers: Record<string, Answer>;`
- `QuestionReport`: `given: Answer | null;` и `key: string[] | null;` (комментарий: «верные записи краткого ответа; null — скрыто или у вопроса есть варианты»). На этапах 3–4 тип `key` расширится.
- `QuestionStat`: `wrongAnswers: { text: string; count: number }[];`
- Удалить устаревший комментарий «Этап 1: один или несколько…» у `QuestionType`.

**Step 4: Run** `pnpm -r typecheck` → Expected: ошибки в `apps/desktop` и `apps/student` (места, где ответ — `string[]`). Их исправляют задачи 8–13. Коммит — после Task 13, либо сейчас с `--no-verify` нет: в репозитории нет хуков, просто коммитить после Task 8.

---

### Task 8: Модель конструктора (`model.ts`) + тесты

**Files:**
- Modify: `apps/desktop/src/model.ts`
- Create: `apps/desktop/src/model.test.ts`

**Step 1: Failing tests**

```ts
import { describe, expect, it } from "vitest";
import { shortData } from "@testor/shared";
import { changeType, newQuestion, questionIssues, toggleCorrect } from "./model";

describe("типы вопросов", () => {
  it("новый вопрос каждого типа", () => {
    expect(newQuestion("truefalse").options.map((o) => o.text)).toEqual(["Верно", "Неверно"]);
    const s = newQuestion("short");
    expect(s.options).toEqual([]);
    expect(shortData(s)).toEqual({ answers: [""], numeric: false, tolerance: null });
    expect(newQuestion().options).toHaveLength(4);
  });

  it("смена типа переносит, что можно", () => {
    const q = { ...newQuestion("multiple"), text: "Т", points: 2 };
    q.options[0] = { ...q.options[0], text: "0,5", correct: true };
    q.options[1] = { ...q.options[1], text: "1/2", correct: true };
    const s = changeType(q, "short");
    expect([s.text, s.points, s.options.length]).toEqual(["Т", 2, 0]);
    expect(shortData(s)).toEqual({ answers: ["0,5", "1/2"], numeric: true, tolerance: null });
    const back = changeType(s, "single");
    expect(back.options.map((o) => [o.text, o.correct])).toEqual([["0,5", true], ["1/2", false]]);
    expect(changeType(q, "truefalse").options.map((o) => o.text)).toEqual(["Верно", "Неверно"]);
  });

  it("«верно / неверно» — как переключатель", () => {
    const q = newQuestion("truefalse");
    const t = toggleCorrect(toggleCorrect(q, q.options[0].id), q.options[1].id);
    expect(t.options.map((o) => o.correct)).toEqual([false, true]);
  });

  it("замечания по типам", () => {
    const s = { ...newQuestion("short"), text: "?" };
    expect(questionIssues(s)).toEqual(["Не указан верный ответ"]);
    expect(questionIssues({ ...s, data: { answers: ["abc"], numeric: true } })).toEqual(["Числовой ответ записан не числом"]);
    expect(questionIssues({ ...s, data: { answers: ["1/2"] } })).toEqual([]);
  });
});
```

**Step 2: Run** `pnpm --filter @testor/desktop test` → FAIL.

**Step 3: Implementation** (`model.ts`):

```ts
import { shortData, type AnswerOption, type Asset, type Question, type QuestionType, type TestDoc } from "@testor/shared";

export const TRUE_FALSE = ["Верно", "Неверно"];

/** Похоже на число: «0,5», «-3», «1/2», «1 1/2» (для подсказки «числовой ответ»; проверяет Rust). */
export const looksNumeric = (s: string) => /^\s*[-−–]?\s*(\d+\s+)?\d*[.,]?\d+(\s*\/\s*\d+)?\s*$/.test(s);

export function newQuestion(type: QuestionType = "single"): Question {
  const base: Question = { id: uid(), type, text: "", imageId: null, points: 1, data: {}, options: [] };
  switch (type) {
    case "truefalse":
      return { ...base, options: TRUE_FALSE.map((text) => ({ ...newOption(), text })) };
    case "short":
      return { ...base, data: { answers: [""], numeric: false, tolerance: null } };
    default:
      return { ...base, options: [newOption(), newOption(), newOption(), newOption()] };
  }
}

/** Смена типа: текст, картинка и баллы сохраняются; ответы переносятся, где это имеет смысл. */
export function changeType(q: Question, type: QuestionType): Question {
  if (type === q.type) return q;
  const keep = { id: q.id, text: q.text, imageId: q.imageId, points: q.points };
  switch (type) {
    case "short": {
      const right = q.options.filter((o) => o.correct && o.text.trim()).map((o) => o.text.trim());
      const answers = right.length ? right : [""];
      return { ...keep, type, options: [], data: { answers, numeric: right.length > 0 && right.every(looksNumeric), tolerance: null } };
    }
    case "truefalse":
      return { ...keep, type, data: {}, options: TRUE_FALSE.map((text) => ({ ...newOption(), text })) };
    default: {
      let options =
        q.type === "short"
          ? shortData(q).answers.filter((a) => a.trim()).map((text) => ({ ...newOption(), text, correct: true }))
          : q.type === "truefalse"
            ? q.options.map((o) => ({ ...o, id: uid() }))
            : q.options;
      while (options.length < 2) options = [...options, newOption()];
      if (type === "single") {
        const first = options.findIndex((o) => o.correct);
        options = options.map((o, i) => ({ ...o, correct: i === first }));
      }
      return { ...keep, type, data: {}, options };
    }
  }
}
```

`toggleCorrect`: условие `q.type === "single"` заменить на `q.type !== "multiple"`.

`questionIssues`:

```ts
export function questionIssues(q: Question): string[] {
  const issues: string[] = [];
  if (!q.text.trim() && !q.imageId) issues.push("Нет текста вопроса");
  if (q.type === "short") {
    const d = shortData(q);
    const filled = d.answers.filter((a) => a.trim());
    if (!filled.length) issues.push("Не указан верный ответ");
    else if (d.numeric && !filled.every(looksNumeric)) issues.push("Числовой ответ записан не числом");
  } else {
    if (q.options.length < 2) issues.push("Нужно минимум 2 варианта ответа");
    if (q.options.some((o) => !o.text.trim() && !o.imageId)) issues.push("Есть пустой вариант ответа");
    if (!q.options.some((o) => o.correct)) issues.push("Не отмечен правильный ответ");
  }
  if (!(q.points > 0)) issues.push("Баллы должны быть больше нуля");
  return issues;
}
```

`isQuestionEmpty`: для `short` — `!q.text.trim() && !q.imageId && shortData(q).answers.every((a) => !a.trim())`.

Внимание: `looksNumeric` в TS — только подсказка. Если Rust и TS разойдутся (например, `1 000`), Rust откажет при запуске работы с понятной ошибкой — это допустимо. Добавить `1 000` в регулярку не нужно (YAGNI).

**Step 4: Run** `pnpm --filter @testor/desktop test` → PASS (все старые тесты тоже).

**Step 5: Commit** — `git add packages/shared apps/desktop/src/model.ts apps/desktop/src/model.test.ts && git commit -m "Модель конструктора: типы «верно / неверно» и «краткий ответ»"`.

---

### Task 9: Редактор вопроса — выпадающий список и «краткий ответ»

**Files:**
- Modify: `apps/desktop/src/components/QuestionEditor.tsx`
- Create: `apps/desktop/src/components/ShortAnswerEditor.tsx`
- Modify: `apps/desktop/src/style.css` (стили рядом с `.options-title`, ≈ строка 511)

**Step 1: Выпадающий список.** В `QuestionEditor.tsx` заменить блок `<div className="seg" role="radiogroup" …>…</div>` на:

```tsx
        <label className="meta-field">
          <span className="label">Тип</span>
          <select className="select" value={q.type} onChange={(e) => onChange(changeType(q, e.target.value as QuestionType))}>
            {QUESTION_TYPES.map(({ type, label }) => (
              <option key={type} value={type}>
                {label}
              </option>
            ))}
          </select>
        </label>
```

(`QUESTION_TYPES` импортировать из `@testor/shared`.)

**Step 2: Тело по типу.** Всё от `<div className="options-title">` до конца `options-foot` вынести во внутреннюю функцию `choiceBody()` и рендерить:

```tsx
      {q.type === "short" ? <ShortAnswerEditor question={q} onChange={onChange} /> : choiceBody()}
```

Для `truefalse` внутри `choiceBody`:
- подсказка: `отметьте верное`;
- текст вариантов — `<span className="option-text">` вместо `<input>` (только чтение);
- скрыть `option-tools` (картинка, ↑, ↓, ×) и весь `options-foot`.

Сделать через `const fixed = q.type === "truefalse";`. Радиокнопка — для `q.type !== "multiple"` (заменить все проверки `q.type === "single"` в разметке).

**Step 3: `ShortAnswerEditor.tsx`**

```tsx
import { useEffect, useState } from "react";
import { shortData, type Question } from "@testor/shared";
import { Check } from "./Controls";
import { Icon } from "./Icon";

/** «Краткий ответ»: верные записи ответа, числовой режим и допуск. */
export function ShortAnswerEditor({ question: q, onChange }: { question: Question; onChange: (q: Question) => void }) {
  const d = shortData(q);
  const [focus, setFocus] = useState<number | null>(null);
  const set = (patch: Partial<typeof d>) => onChange({ ...q, data: { ...d, ...patch } });
  const setAnswer = (i: number, text: string) => set({ answers: d.answers.map((a, j) => (j === i ? text : a)) });

  useEffect(() => {
    if (focus === null) return;
    document.querySelector<HTMLInputElement>(`[data-short="${focus}"]`)?.focus();
    setFocus(null);
  }, [focus]);

  return (
    <div className="short-edit">
      <div className="options-title">
        <span className="kicker">Верный ответ</span>
        <span className="hint">можно несколько записей: 0,5 · 1/2 · половина</span>
      </div>
      {d.answers.map((a, i) => (
        <div key={i} className="option">
          <span className="correct-mark on">
            <Icon name="check" size={12} stroke={2.2} />
          </span>
          <input
            data-short={i}
            className="option-text"
            placeholder={i === 0 ? "Например, 0,5" : "Ещё одна запись"}
            value={a}
            onChange={(e) => setAnswer(i, e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                set({ answers: [...d.answers.slice(0, i + 1), "", ...d.answers.slice(i + 1)] });
                setFocus(i + 1);
              } else if (e.key === "Backspace" && !a && d.answers.length > 1) {
                e.preventDefault();
                set({ answers: d.answers.filter((_, j) => j !== i) });
                setFocus(Math.max(0, i - 1));
              }
            }}
          />
          {d.answers.length > 1 && (
            <button className="btn btn-icon" title="Удалить запись" onClick={() => set({ answers: d.answers.filter((_, j) => j !== i) })}>
              <Icon name="x" />
            </button>
          )}
        </div>
      ))}
      <div className="options-foot">
        <button className="btn btn-ghost" onClick={() => { set({ answers: [...d.answers, ""] }); setFocus(d.answers.length); }}>
          <Icon name="plus" /> Ещё запись ответа
        </button>
        <span className="small muted">Регистр, ё/е, лишние пробелы, запятая или точка — не важны</span>
      </div>
      <div className="short-numeric">
        <Check checked={d.numeric} onChange={(numeric) => set({ numeric })}>
          Числовой ответ <span className="hint">— 0,5 = 0.5 = 1/2</span>
        </Check>
        {d.numeric && (
          <label className="meta-field">
            <span className="label">Допуск ±</span>
            <input
              className="input short num"
              type="number"
              min={0}
              step="any"
              placeholder="0"
              value={d.tolerance ?? ""}
              onChange={(e) => set({ tolerance: Number.isFinite(e.target.valueAsNumber) ? e.target.valueAsNumber : null })}
            />
          </label>
        )}
      </div>
    </div>
  );
}
```

CSS:

```css
.short-edit { display: flex; flex-direction: column; }
.short-numeric { display: flex; align-items: center; gap: 24px; margin-top: 14px; }
```

**Step 4: Проверка глазами.** Окно учителя открывается в обычном браузере с заглушкой команд (`apps/desktop/src/devMock.ts`): `cd apps/desktop && npx vite --port 1420`, открыть `http://localhost:1420`, «Тесты» → «Новый тест», переключить тип каждого вопроса, ввести ответы, сохранить нельзя (заглушка) — но редактор и замечания внизу вопроса должны работать. Снимок в светлой и тёмной теме (переключатель в шапке).

**Step 5:** `pnpm -r typecheck` (в `apps/desktop` ошибок быть не должно, кроме `Preview.tsx` — следующая задача). Коммит: `git commit -m "Конструктор: выбор типа вопроса списком, редактор краткого ответа"`.

---

### Task 10: Предпросмотр (`Preview.tsx`)

**Files:** Modify `apps/desktop/src/components/Preview.tsx`

- Состояние ответов: `Record<string, Answer>`; «отвечен» — `!answerIsEmpty(...)`.
- Подсказка над вариантами: `single`/`truefalse` — «Выберите один ответ»; `multiple` — «Выберите все верные ответы»; `short` — «Введите ответ».
- Для `short` вместо вариантов: `<input className="ph-input" placeholder="Ваш ответ" value={answerText(answers[q.id])} onChange={…} />`.
- Радиокнопки — для `q.type !== "multiple"`.
- CSS `.ph-input` рядом с `.ph-opt` в `style.css`: рамка как у `.ph-opt`, высота 44px, шрифт как у вариантов.

Проверка: в браузере (как в Task 9) «Предпросмотр» показывает все 4 типа. `pnpm -r typecheck` — без ошибок в desktop. Коммит.

---

### Task 11: Быстрый ввод (`quickInput.ts`) + тесты

**Files:** Modify `apps/desktop/src/quickInput.ts`, `apps/desktop/src/quickInput.test.ts`; Modify `apps/desktop/src/components/QuickInput.tsx` (подсказка и пример).

**Правила:**
1. Блок без вариантов и со строкой `Ответ: 0,5; 1/2` → `short`, `answers = ["0,5","1/2"]` (разделитель записей — `;`, т. к. запятая — десятичный знак), `numeric` — если все записи `looksNumeric`.
2. Ровно два варианта, тексты (без маркеров и `*`) «Верно»/«Неверно» в любом регистре (также «Да»/«Нет» → оставить как `single`) → `truefalse` с правильным, отмеченным `*` или строкой «Ответ: верно».
3. Блок без вариантов и без «Ответ:» — как сейчас: предупреждение «Меньше двух вариантов ответа».

**Step 1: Failing tests:**

```ts
  it("краткий ответ: строка «Ответ» без вариантов", () => {
    const [p] = parseQuickInput(`Сколько будет 1/4 + 1/4?
Ответ: 0,5; 1/2`);
    expect(p.question.type).toBe("short");
    expect(p.question.data).toEqual({ answers: ["0,5", "1/2"], numeric: true, tolerance: null });
    expect(p.warnings).toEqual([]);
  });

  it("краткий ответ словом", () => {
    const [p] = parseQuickInput(`Столица Франции?
Ответ: Париж`);
    expect(p.question.data).toEqual({ answers: ["Париж"], numeric: false, tolerance: null });
  });

  it("верно / неверно", () => {
    const [p] = parseQuickInput(`1/2 больше 1/3
*Верно
Неверно`);
    expect(p.question.type).toBe("truefalse");
    expect(p.question.options.map((o) => [o.text, o.correct])).toEqual([["Верно", true], ["Неверно", false]]);
    const [q] = parseQuickInput(`1/2 меньше 1/3
Верно
Неверно
Ответ: неверно`);
    expect(q.question.options.map((o) => o.correct)).toEqual([false, true]);
  });
```

**Step 2:** run → FAIL. **Step 3:** реализация в `parseBlock`:
- после отделения `answerSpec`, если `lines.length === 1` (только текст вопроса) и `answerSpec !== null` → собрать вопрос `newQuestion("short")`, `text` (с разбором баллов, как сейчас), `data.answers = answerSpec.split(";").map(trim).filter(Boolean)`, `numeric = answers.every(looksNumeric)`; вернуть без предупреждений.
- для «верно/неверно»: после построения `q.options`, если их ровно 2 и тексты в нижнем регистре — `["верно","неверно"]`: `q.type = "truefalse"`; если `answerSpec` — «верно»/«неверно» (без учёта регистра) — отметить соответствующий вариант (обработать до `applyAnswerSpec`, иначе тот выдаст предупреждение «не найден вариант»).
- Обновить комментарий-описание формата в начале файла (две новые строки примеров).

**Step 4:** run → PASS (все старые тесты тоже). В `QuickInput.tsx` дополнить `EXAMPLE` двумя вопросами (краткий ответ, верно/неверно) и строку `quick-help`: «**Краткий ответ** — без вариантов, строка `Ответ: 0,5; 1/2`.» Коммит.

---

### Task 12: Телефон — ввод краткого ответа (`WorkScreen.tsx`)

**Files:**
- Modify: `apps/student/src/api.ts` — `workAnswer(token, questionId, answer: Answer)` шлёт `{ questionId, answer }`.
- Modify: `apps/student/src/WorkScreen.tsx`
- Modify: `apps/student/src/token.ts:50` — `hasPendingAnswers` не меняется (JSON-объект); проверить, что работает с новыми значениями.
- Modify: `apps/student/src/style.css` (рядом с `.opt`, ≈ строка 149)

**Изменения в `WorkScreen.tsx`:**
1. `type Answers = Record<string, Answer>;` Все проверки «отвечен» `answers[x.id]?.length` → `!answerIsEmpty(answers[x.id])` (в `qmap`, `answeredCount`, `unanswered`, `commit`, `isCommitted`). `drafts` — тоже `Answers`.
2. `selected(qid)` → возвращает `answerChoice(...)` для выбора. Добавить `typed(qid)`: `answerText(locked && answerIsEmpty(answers[qid]) ? drafts[qid] : answers[qid])`.
3. `send(qid, answer: Answer, now = true)`: как сейчас, но `flush()` вызывается только при `now`. Для текста — `send(q.id, text, false)`: ответ сразу в `pending` и `localStorage`, уходит периодической отправкой (`FLUSH_MS`).
4. Переход между вопросами (`Назад`, `Далее`, клик в `qmap`) — обернуть в `go(i)`: `flush(); setIndex(i);`.
5. Рендер тела вопроса:

```tsx
        <div class="note">{HINT[q.type]}</div>
        {q.type === "short" ? (
          <input
            class={`short-input${isCommitted(q.id) ? " locked" : ""}`}
            type="text"
            inputMode="text"
            autoComplete="off"
            autoCapitalize="off"
            spellcheck={false}
            enterKeyHint="done"
            maxLength={200}
            placeholder={q.data.numeric ? "Число, например 0,5 или 1/2" : "Ваш ответ"}
            readOnly={isCommitted(q.id)}
            value={typed(q.id)}
            onInput={(e) => {
              const text = (e.target as HTMLInputElement).value;
              if (locked) setDrafts({ ...drafts, [q.id]: text });
              else send(q.id, text, false);
            }}
            onBlur={() => !locked && flush()}
          />
        ) : (
          <div class="options">…как сейчас; radio — для q.type !== "multiple"…</div>
        )}
```

```ts
const HINT: Record<PublicQuestion["type"], string> = {
  single: "Выберите один ответ",
  truefalse: "Выберите один ответ",
  multiple: "Выберите все верные ответы",
  short: "Введите ответ",
};
```

6. «Ответить» (lock): `disabled={answerIsEmpty(drafts[q.id])}`; `commit` отправляет `send(q.id, drafts[q.id])` (сразу, `now = true`).
7. Заметка «Ответ принят — изменить его нельзя» — без изменений.

CSS:

```css
.short-input { width: 100%; height: 58px; padding: 0 16px; border-radius: 4px; border: 1px solid var(--divider); background: transparent; font-family: var(--font-heading); font-size: 24px; font-weight: 600; font-variant-numeric: lining-nums tabular-nums; color: var(--text); }
.short-input:focus { outline: none; border-color: var(--accent); background: var(--accent-a07); }
.short-input.locked { color: var(--n600); }
```

(Цвета — только существующими переменными; `color-mix`/`:has` не использовать — iOS 15.)

**Проверка:** `pnpm --filter @testor/student build` без ошибок; `pnpm -r typecheck`. Коммит: «Телефон: ввод краткого ответа и «верно / неверно»».

---

### Task 13: Разбор у ученика, картинкой и у учителя; сводка «По вопросам»

**Files:**
- Modify: `apps/student/src/Finished.tsx` (блок `review-item`, ≈ строка 105)
- Modify: `apps/student/src/reportImage.ts` (цикл вариантов в `draw`, ≈ строка 145)
- Modify: `apps/desktop/src/components/AttemptDetail.tsx`
- Modify: `apps/desktop/src/components/QuestionStats.tsx`
- Modify: `apps/desktop/src/devMock.ts` (`work_stats` → `wrongAnswers: []`; `attempt_detail` → `given: null, key: null`)

**Разбор краткого ответа (ученик, `Finished.tsx`)** — если `q.type === "short"`, вместо списка вариантов:

```tsx
{q.type === "short" && (
  <>
    {q.given !== null && (
      <div class={`review-opt chosen ${q.isCorrect ? "right" : "wrong"}`}>
        <span class="ring" />
        <span>{answerText(q.given)}</span>
        <span class="opt-note">{q.isCorrect ? "ваш ответ · верно" : "ваш ответ"}</span>
      </div>
    )}
    {q.key && !q.isCorrect && (
      <div class="review-opt right">
        <span class="ring" />
        <span>{q.key.join(" · ")}</span>
        <span class="opt-note">верный</span>
      </div>
    )}
  </>
)}
```

**`reportImage.ts`**: перед циклом по `q.options` — та же логика для `short`: строка «ваш ответ» (цвет `C.ok`/`C.bad`, кружок закрашен) и, если `q.key && !q.isCorrect`, строка верного ответа (цвет `C.ok`, пометка «верный»). Использовать существующие `wrap`/`text` и шаг `y += 38`, как у вариантов. Проверить, что высота считается в «сухом» проходе (`dry`) так же, как при рисовании (код общий — достаточно не ветвить по `dry`).

**`AttemptDetail.tsx`**: для `short` — строка «ответ: …» (`ok-text`/`bad-text`) и «верно: 0,5 · 1/2» (`muted`), по образцу `panel-opt`.

**`QuestionStats.tsx`**: в раскрытом вопросе, если `q.wrongAnswers.length` — после вариантов (у краткого ответа вариантов нет):

```tsx
{q.wrongAnswers.length > 0 && <div className="kicker" style={{ marginTop: 6 }}>Частые ошибки</div>}
{q.wrongAnswers.map((w) => (
  <div key={w.text} className="bad-text">
    <span>{w.text}</span>
    <span className="num">{w.count}</span>
  </div>
))}
```

**Проверка:** `pnpm -r typecheck` — 0 ошибок во всех пакетах; `pnpm --filter @testor/desktop test`; `pnpm --filter @testor/student build`. Коммит: «Разбор и сводка для краткого ответа».

---

### Task 14: Демо-тест отладочного сервера и сквозная проверка

**Files:**
- Modify: `apps/desktop/src-tauri/src/devserver.rs` — `demo_test()` (≈ строка 206): добавить в конец вопросы
  - `q5` `short`: «Запишите 1/4 + 1/4 десятичной дробью», `data = {"answers":["0,5"],"numeric":true}`, `options: vec![]`;
  - `q6` `truefalse`: «1/2 больше 1/3», варианты `t` «Верно» (верный), `f` «Неверно».

**Сквозная проверка** (playwright-core + системный Chrome; скрипт держать во временной папке, в репозиторий не класть):

1. `cd apps/desktop/src-tauri && pnpm --filter @testor/student build && cargo run --features devserver --bin devserver` (сервер на `http://localhost:8765`).
2. Сценарий (Chrome через `chromium.launch({ executablePath: "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" })`, вьюпорт 390×844):
   - `GET /dev/end`, `GET /dev/start?mode=open`;
   - телефон: открыть `/`, ввести имя в `.name-input`, нажать `.enter .btn-primary`;
   - `GET /dev/work?results=immediate&show=1`;
   - ответить на все вопросы; в `q5` ввести `1/2` в `.short-input`, перейти «Далее»; в `q6` выбрать «Верно»;
   - «Сдать работу» → подтвердить;
   - ожидать: на экране результата `6 из 6` верно; «Разбор по вопросам» показывает «ваш ответ · верно» у краткого ответа;
   - повторить с `GET /dev/work?lock=1`: в `q5` кнопка «Ответить» неактивна при пустом поле, после «Ответить» поле только для чтения;
   - снимок `Finished` и экрана вопроса `q5`.
3. Окно учителя (заглушка): `cd apps/desktop && npx vite --port 1420` → вкладка «Тесты» → новый тест → все 4 типа, предпросмотр, быстрый ввод с примером. Снимки светлой и тёмной темы.
4. Остановить devserver и vite.

**Финальные команды (все должны пройти):**

```bash
cd apps/desktop/src-tauri && cargo test && cargo clippy --all-targets --features devserver
cd ../../.. && pnpm -r typecheck && pnpm --filter @testor/desktop test && pnpm --filter @testor/student build
```

**Docs:** в `docs/CONSTRUCTOR.md` у этапа 1 дописать «Сделано (дата)» и отступления от плана, если были. Коммит: «Демо-тест с кратким ответом; этап 1 конструктора готов».
