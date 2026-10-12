# Этап 3. «Соответствие» и «Порядок» — план реализации

> **For Claude:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task.

**Goal:** Два новых типа вопроса. «Соответствие»: пары «слева — справа» плюс лишние варианты справа; ученик для каждого левого выбирает правый. «Порядок»: элементы в правильном порядке; ученик получает их перемешанными и расставляет. Засчитывается только полностью верный ответ.

**Architecture:** Настройки — в `question.data` (схема файла не меняется). Ответ — `Answer::Map` (соответствие: id левого → id правого) и `Answer::Choice` (порядок: id элементов по порядку) из этапа 1. Перемешивание правых / элементов — у каждого ученика своё, хранится в попытке (`attempts.option_order`, как порядок вариантов сейчас). Картинки внутри `data` учитываются при сохранении файла через общий обход JSON.

**Tech Stack:** Rust, React, Preact, vitest.

**Зависит от:** этапы 1 и 2 (`Answer`, `QUESTION_TYPES`, `MathTextInput`, `MathText`).

---

## Перед началом
- Раздел «Перед началом» плана этапа 1; контракт формул — план этапа 2.
- Буквы правых вариантов: `АБВГДЕЖЗИКЛМН` (как `LETTERS` в `WorkScreen.tsx`).

## Контракт данных

```jsonc
// Соответствие (type: "matching"), options: []
"data": {
  "pairs":  [ { "id": "p1", "left": "Франция", "leftImageId": null, "right": "Париж", "rightImageId": null } ],
  "extras": [ { "id": "x1", "text": "Лондон", "imageId": null } ]   // лишние справа, можно []
}
// Ответ ученика: { "p1": "p1", "p2": "x1" }  — id левого (= id пары) → id выбранного правого
//   (правый у пары имеет тот же id, что и пара; у лишнего — свой id).

// Порядок (type: "ordering"), options: []
"data": { "items": [ { "id": "i1", "text": "Прочитать условие", "imageId": null } ] }  // правильный порядок
// Ответ ученика: ["i2","i1","i3"]
```

Телефону (`PublicQuestion.data`):
- соответствие: `{ "left": [{id,text,imageId}], "right": [{id,text,imageId}] }` — левые в порядке учителя, правые перемешаны (порядок из попытки);
- порядок: `{ "items": [{id,text,imageId}] }` — перемешаны (порядок из попытки).

Разбор (`QuestionReport`): новое поле `parts` — то же, что видел телефон; `key` — правильный ответ (соответствие: `{leftId: rightId}`, порядок: `[ids]`) или `null`, если скрыт.

---

### Task 1: Картинки внутри `data` не теряются при сохранении (Rust)

**Files:** Modify `apps/desktop/src-tauri/src/test_file.rs` (функция `save`, ≈ строка 110), тест там же.

**Step 1: Failing test** (в `mod tests`, по образцу теста, который проверяет `assets.contains_key("img1")` и `!…("unused")`):

```rust
    #[test]
    fn images_inside_data_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.test");
        let mut doc = sample(); // существующий помощник теста в этом модуле; если называется иначе — взять его
        doc.questions[0].data = serde_json::json!({ "pairs": [{ "id": "p1", "left": "", "leftImageId": "img2", "right": "x" }] });
        doc.assets.insert("img2".into(), Asset { mime: "image/png".into(), data: "AAAA".into() });
        save(&path, &doc, 1).unwrap();
        assert!(open(&path).unwrap().assets.contains_key("img2"));
    }
```

**Step 2:** `cargo test test_file::` → FAIL.

**Step 3:** заменить сбор `used`:

```rust
    let mut used: HashSet<String> = HashSet::new();
    for q in &doc.questions {
        used.extend(q.image_id.clone());
        used.extend(q.options.iter().filter_map(|o| o.image_id.clone()));
        collect_image_ids(&q.data, &mut used);
    }
    doc.assets.retain(|id, _| used.contains(id));
```

```rust
/// Картинки в настройках типа: любые строковые поля, имя которых оканчивается на `imageId`.
fn collect_image_ids(v: &serde_json::Value, out: &mut HashSet<String>) {
    match v {
        serde_json::Value::Object(map) => {
            for (k, x) in map {
                match x {
                    serde_json::Value::String(id) if k.ends_with("imageId") || k.ends_with("ImageId") => {
                        out.insert(id.clone());
                    }
                    _ => collect_image_ids(x, out),
                }
            }
        }
        serde_json::Value::Array(items) => items.iter().for_each(|x| collect_image_ids(x, out)),
        _ => {}
    }
}
```

**Step 4:** PASS. **Step 5:** коммит «Картинки в настройках вопроса сохраняются в файле».

Тот же обход нужен в TS? Нет: окно учителя отправляет все картинки, лишние отбрасывает Rust.

---

### Task 2: Проверка, данные и форма ответа (Rust, `works.rs`)

**Files:** Modify `apps/desktop/src-tauri/src/works.rs`

**Step 1: Failing tests:**

```rust
    pub fn matching_question() -> Question {
        Question {
            id: "m".into(),
            kind: "matching".into(),
            text: "Столицы".into(),
            image_id: None,
            points: 2.0,
            data: serde_json::json!({
                "pairs": [
                    { "id": "p1", "left": "Франция", "right": "Париж" },
                    { "id": "p2", "left": "Италия", "right": "Рим" }
                ],
                "extras": [{ "id": "x1", "text": "Лондон" }]
            }),
            options: vec![],
        }
    }

    pub fn ordering_question() -> Question {
        Question {
            id: "o".into(),
            kind: "ordering".into(),
            text: "По возрастанию".into(),
            image_id: None,
            points: 1.0,
            data: serde_json::json!({ "items": [
                { "id": "i1", "text": "1/4" }, { "id": "i2", "text": "1/3" }, { "id": "i3", "text": "1/2" }
            ] }),
            options: vec![],
        }
    }

    fn map(pairs: &[(&str, &str)]) -> Answer {
        Answer::Map(pairs.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect())
    }

    #[test]
    fn matching_and_ordering_grading() {
        let m = matching_question();
        assert_eq!(grade_question(&m, &map(&[("p1", "p1"), ("p2", "p2")])), 2.0);
        assert_eq!(grade_question(&m, &map(&[("p1", "p1"), ("p2", "x1")])), 0.0);
        assert_eq!(grade_question(&m, &map(&[("p1", "p1")])), 0.0, "не все пары");
        let o = ordering_question();
        assert_eq!(grade_question(&o, &pick(&["i1", "i2", "i3"])), 1.0);
        assert_eq!(grade_question(&o, &pick(&["i2", "i1", "i3"])), 0.0);
    }

    #[test]
    fn matching_and_ordering_validation() {
        let mut doc = sample_doc();
        doc.questions = vec![matching_question(), ordering_question()];
        assert!(validate_test(&doc).is_ok());
        let mut bad = doc.clone();
        bad.questions[0].data["pairs"].as_array_mut().unwrap().pop();
        assert!(validate_test(&bad).unwrap_err().to_string().contains("минимум 2 пары"));
        let mut bad = doc.clone();
        bad.questions[0].data["pairs"][0]["right"] = serde_json::json!("");
        assert!(validate_test(&bad).unwrap_err().to_string().contains("пустая"));
        let mut bad = doc.clone();
        bad.questions[1].data["items"] = serde_json::json!([{ "id": "i1", "text": "a" }]);
        assert!(validate_test(&bad).unwrap_err().to_string().contains("минимум 2 элемента"));
    }

    #[test]
    fn answer_shape_for_new_types() {
        let m = matching_question();
        assert!(check_answer(&m, &map(&[("p1", "x1")])).is_ok());
        assert!(check_answer(&m, &map(&[("zz", "p1")])).is_err(), "нет такого левого");
        assert!(check_answer(&m, &map(&[("p1", "zz")])).is_err(), "нет такого правого");
        assert!(check_answer(&m, &map(&[("p1", "p2"), ("p2", "p2")])).is_err(), "правый занят дважды");
        let o = ordering_question();
        assert!(check_answer(&o, &pick(&["i3", "i1", "i2"])).is_ok());
        assert!(check_answer(&o, &pick(&["i1", "i2"])).is_err(), "не все элементы");
        assert!(check_answer(&o, &pick(&["i1", "i1", "i2"])).is_err());
    }
```

Решение по повтору правого: **один правый — одному левому** (как в бумажных тестах; ученик видит, что вариант уже занят). Отражено в UI телефона (Task 6).

**Step 2:** FAIL.

**Step 3: Implementation**

```rust
pub const QUESTION_KINDS: &[&str] = &["single", "multiple", "truefalse", "short", "matching", "ordering"];

/// Элемент со стороной/текстом и картинкой (пары, лишние, элементы порядка).
#[derive(Deserialize, Serialize, Default, Debug, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct Item {
    pub id: String,
    pub text: String,
    pub image_id: Option<String>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct Pair {
    pub id: String,
    pub left: String,
    pub left_image_id: Option<String>,
    pub right: String,
    pub right_image_id: Option<String>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct MatchingData {
    pub pairs: Vec<Pair>,
    pub extras: Vec<Item>,
}

impl MatchingData {
    pub fn of(q: &Question) -> Self {
        serde_json::from_value(q.data.clone()).unwrap_or_default()
    }
    /// Левые — в порядке учителя.
    pub fn lefts(&self) -> Vec<Item> {
        self.pairs.iter().map(|p| Item { id: p.id.clone(), text: p.left.clone(), image_id: p.left_image_id.clone() }).collect()
    }
    /// Правые: ответы пар (id пары) и лишние.
    pub fn rights(&self) -> Vec<Item> {
        self.pairs
            .iter()
            .map(|p| Item { id: p.id.clone(), text: p.right.clone(), image_id: p.right_image_id.clone() })
            .chain(self.extras.iter().cloned())
            .collect()
    }
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct OrderingData {
    pub items: Vec<Item>,
}

impl OrderingData {
    pub fn of(q: &Question) -> Self {
        serde_json::from_value(q.data.clone()).unwrap_or_default()
    }
}
```

`question_problem` — добавить ветки:

```rust
        "matching" => matching_problem(&MatchingData::of(q)),
        "ordering" => ordering_problem(&OrderingData::of(q)),
```

```rust
fn blank(text: &str, image: &Option<String>) -> bool {
    text.trim().is_empty() && image.is_none()
}

fn matching_problem(d: &MatchingData) -> Option<&'static str> {
    if d.pairs.len() < 2 {
        Some("нужно минимум 2 пары")
    } else if d.pairs.iter().any(|p| blank(&p.left, &p.left_image_id) || blank(&p.right, &p.right_image_id)) {
        Some("есть пустая сторона пары")
    } else if d.extras.iter().any(|x| blank(&x.text, &x.image_id)) {
        Some("есть пустой лишний вариант")
    } else {
        None
    }
}

fn ordering_problem(d: &OrderingData) -> Option<&'static str> {
    if d.items.len() < 2 {
        Some("нужно минимум 2 элемента")
    } else if d.items.iter().any(|i| blank(&i.text, &i.image_id)) {
        Some("есть пустой элемент")
    } else {
        None
    }
}
```

`grade_question` — ветки:

```rust
        "matching" => {
            let d = MatchingData::of(q);
            match answer {
                Answer::Map(m) => d.pairs.iter().all(|p| m.get(&p.id) == Some(&p.id)),
                _ => false,
            }
        }
        "ordering" => {
            let d = OrderingData::of(q);
            let order: Vec<&str> = d.items.iter().map(|i| i.id.as_str()).collect();
            answer.choice().iter().map(String::as_str).eq(order.into_iter())
        }
```

`check_answer` — ветки (сделать функцию `pub(crate)` для теста):

```rust
        ("matching", Answer::Map(m)) => {
            let d = MatchingData::of(q);
            let rights: HashSet<String> = d.rights().into_iter().map(|i| i.id).collect();
            let mut used = HashSet::new();
            for (left, right) in m {
                if right.is_empty() {
                    continue; // пара ещё не выбрана
                }
                if !d.pairs.iter().any(|p| &p.id == left) || !rights.contains(right) {
                    return Err(AppError::new("Нет такого варианта ответа"));
                }
                if !used.insert(right) {
                    return Err(AppError::new("Этот вариант уже выбран для другой строки"));
                }
            }
            Ok(())
        }
        ("ordering", Answer::Choice(ids)) => {
            let mut a: Vec<&String> = ids.iter().collect();
            let mut b: Vec<&String> = OrderingData::of(q).items.iter().map(|i| &i.id).collect();
            a.sort();
            b.sort();
            if a == b { Ok(()) } else { Err(AppError::new("Нужно расставить все элементы")) }
        }
```

**Перемешивание в `open_attempt`** (≈ строка 588): сейчас `option_order` строится по `q.options`. Заменить построение на функцию:

```rust
/// Порядок, в котором ученик видит варианты / правые / элементы.
fn shown_order(q: &Question, shuffle_options: bool) -> Vec<String> {
    match q.kind.as_str() {
        // Правые и элементы перемешиваются всегда: иначе ответ виден по расположению.
        "matching" => {
            let mut ids: Vec<String> = MatchingData::of(q).rights().into_iter().map(|i| i.id).collect();
            fastrand::shuffle(&mut ids);
            ids
        }
        "ordering" => {
            let correct: Vec<String> = OrderingData::of(q).items.into_iter().map(|i| i.id).collect();
            let mut ids = correct.clone();
            // Перемешать так, чтобы порядок не совпал с правильным (если элементов больше одного).
            for _ in 0..10 {
                fastrand::shuffle(&mut ids);
                if ids != correct {
                    break;
                }
            }
            ids
        }
        _ => {
            let mut ids: Vec<String> = q.options.iter().map(|o| o.id.clone()).collect();
            if shuffle_options {
                fastrand::shuffle(&mut ids);
            }
            ids
        }
    }
}
```

и `.map(|q| (q.id.clone(), shown_order(q, work.settings.shuffle_options)))`.

Добавить тест: `open_attempt` для работы с `ordering_question` — `option_order["o"]` содержит те же id и **не равен** `["i1","i2","i3"]` (повторить 20 раз — всегда не равен).

**Step 4:** `cargo test works::` → PASS. **Step 5:** коммит «Соответствие и порядок: проверка, форма ответа, перемешивание».

---

### Task 3: Телефону — без правильных ответов; разбор и сводка (Rust)

**Files:** Modify `apps/desktop/src-tauri/src/server.rs` (`public_data`, `work_open`), `apps/desktop/src-tauri/src/reports.rs`.

**`public_data(q, order: Option<&Vec<String>>)`** — принимает порядок из попытки:

```rust
        "matching" => {
            let d = MatchingData::of(q);
            let rights = arrange(d.rights(), order);
            serde_json::json!({ "left": d.lefts(), "right": rights })
        }
        "ordering" => serde_json::json!({ "items": arrange(OrderingData::of(q).items, order) }),
```

```rust
/// Элементы в порядке, который видит ученик.
pub fn arrange(items: Vec<Item>, order: Option<&Vec<String>>) -> Vec<Item> {
    match order {
        Some(ids) => ids.iter().filter_map(|id| items.iter().find(|i| &i.id == id).cloned()).collect(),
        None => items,
    }
}
```

(`arrange` положить в `works.rs` рядом с `Item` — нужна и в `reports.rs`.)

**Тест сервера:** работа с `matching_question` + `ordering_question`; `POST /api/work/open` → `q.data.left` в порядке пар, `q.data.right` — 3 элемента; **в JSON нет поля `pairs`**; `items` — 3 элемента. Ответ `{"questionId":"m","answer":{"p1":"p1","p2":"p2"}}` → 200; сдача → балл 2 (+ порядок, если ответили).

**`reports.rs`:**
- `QuestionReport.parts: Option<serde_json::Value>` — `public_data(q, attempt.option_order.get(&q.id))` для `matching`/`ordering`, иначе `None` (вынести `public_data` в `works.rs` как `pub fn`, чтобы не было зависимости `reports → server`).
- `answer_key`: `"matching"` → `{ p.id: p.id }` по всем парам; `"ordering"` → `[ids в правильном порядке]`.
- `wrong_answers`:
  - `matching`: по каждому неверному ответу — каждая неверная пара отдельной записью `«Франция → Лондон»` (текст левого → текст выбранного правого; через `mathToPlain` не нужно — в Rust текст как есть);
  - `ordering`: неверный порядок целиком — номера элементов по правильному порядку: `«2, 1, 3»`.
- Тест: неверная пара попадает в `wrong_answers` с `count`.

Коммит «Соответствие и порядок на телефоне и в разборе».

---

### Task 4: TS-типы и модель конструктора

**Files:** Modify `packages/shared/src/index.ts`, `apps/desktop/src/model.ts`, `apps/desktop/src/model.test.ts`.

**Типы:**

```ts
export type QuestionType = "single" | "multiple" | "truefalse" | "short" | "matching" | "ordering";
// QUESTION_TYPES: добавить { type: "matching", label: "Соответствие" }, { type: "ordering", label: "Порядок" }

export interface PartItem { id: string; text: string; imageId: string | null }
export interface MatchingPair { id: string; left: string; leftImageId: string | null; right: string; rightImageId: string | null }
export interface MatchingData { pairs: MatchingPair[]; extras: PartItem[] }
export interface OrderingData { items: PartItem[] }
/** Что видит телефон. */
export interface MatchingParts { left: PartItem[]; right: PartItem[] }
export interface OrderingParts { items: PartItem[] }

export function matchingData(q: { data: Record<string, unknown> }): MatchingData { /* безопасное чтение, как shortData */ }
export function orderingData(q: { data: Record<string, unknown> }): OrderingData { /* … */ }
```

`QuestionReport`: `parts: MatchingParts | OrderingParts | null;` `key: string[] | Record<string, string> | null;`

**Модель** (`model.ts`):
- `newQuestion("matching")` → 3 пустые пары, `extras: []`; `newQuestion("ordering")` → 3 пустых элемента.
- `changeType` в/из новых типов: в `matching` — из вариантов: каждый вариант → пара `left = текст варианта, right = ""`; в `ordering` — варианты → элементы (в том же порядке); обратно (`single`/`multiple`) — элементы/левые → варианты без отметок. Текст, картинка, баллы — как в этапе 1.
- `questionIssues` — зеркально Rust: «Нужно минимум 2 пары», «Есть пустая сторона пары», «Есть пустой лишний вариант», «Нужно минимум 2 элемента», «Есть пустой элемент».
- `isQuestionEmpty`, `duplicateQuestion` (новые id для пар/элементов!) — учесть новые типы.

**Тесты** (`model.test.ts`): новый вопрос каждого типа; `changeType(single→ordering)` сохраняет тексты и порядок; `duplicateQuestion(matching)` даёт новые id пар и лишних; замечания.

Коммит «Модель: соответствие и порядок».

---

### Task 5: Редакторы в конструкторе

**Files:**
- Create: `apps/desktop/src/components/MatchingEditor.tsx`, `apps/desktop/src/components/OrderingEditor.tsx`
- Modify: `apps/desktop/src/components/QuestionEditor.tsx` (выбор тела по типу), `apps/desktop/src/style.css`

**MatchingEditor:**
- Заголовок «Пары» и подсказка «слева — что сопоставить, справа — ответ».
- Строка пары: `№` · `MathTextInput` (левое) · стрелка `→` · `MathTextInput` (правое) · инструменты: картинка слева / картинка справа (компонент `ImageSlot compact`, как у вариантов), ↑, ↓, ×.
- Enter в правом поле последней пары — новая пара, фокус в её левое поле; Backspace в пустом левом поле пустой пары — удалить пару (как у вариантов).
- Кнопка «+ Пара».
- Блок «Лишние варианты справа» + подсказка «чтобы последнюю пару нельзя было угадать»: список `MathTextInput` с ×, кнопка «+ Лишний вариант».
- Вставка картинки из буфера в любом поле — в картинку этой стороны.

**OrderingEditor:**
- Заголовок «Элементы — в правильном порядке», подсказка «ученик получит их перемешанными».
- Строка: номер `1.` · `MathTextInput` · картинка · ↑ · ↓ · ×; Enter — следующий элемент; «+ Элемент».

CSS: сетка строки пары `grid-template-columns: 28px 1fr 20px 1fr auto`, стиль полей — как `.option-text`.

**Проверка в браузере** (`npx vite --port 1420`, заглушка): создать вопрос каждого типа, переключать типы туда-обратно, замечания внизу вопроса исчезают при заполнении. Коммит «Конструктор: редакторы соответствия и порядка».

---

### Task 6: Телефон, предпросмотр, разбор

**Files:** Modify `apps/student/src/WorkScreen.tsx`, `apps/student/src/Finished.tsx`, `apps/student/src/reportImage.ts`, `apps/student/src/style.css`, `apps/desktop/src/components/Preview.tsx`, `apps/desktop/src/components/AttemptDetail.tsx`.

Вынести ввод по типам из `WorkScreen.tsx` в `apps/student/src/QuestionInput.tsx` (сейчас ввод вариантов и краткого ответа — внутри `WorkScreen`): `QuestionInput({ q, value, locked, onChange })` — `onChange(answer, now)`. Это упростит добавление типов (и этап 4).

**Соответствие (телефон):**
- Сверху — список правых с буквами: `А  Париж`, `Б  Рим`, `В  Лондон` (`MathText`).
- Ниже — строки левых: текст (картинка) и **выбор буквы** — ряд кнопок‑букв `А Б В` (крупные, 44×44, удобно пальцем); выбранная — подсвечена; буква, занятая другой строкой, — приглушена, но нажать можно: тогда она **переходит** в эту строку (у прежней снимается). Повторное нажатие на выбранную — снять.
- Ответ — `{ leftId: rightId }`; отправка сразу (`now = true`). В режиме запрета перевыбора — черновик и «Ответить» (как у вариантов), «Ответить» доступна, когда выбраны все строки.
- Подсказка над вопросом: «Сопоставьте: для каждой строки выберите букву».

**Порядок (телефон):**
- Список карточек с номерами; у каждой — кнопки ↑ ↓ (44×44). Перестановка сохраняет весь порядок как ответ (`now = true`).
- Пока ученик ничего не трогал — ответа нет; кнопка «Порядок верный — сохранить» под списком сохраняет текущий порядок как ответ.
- Подсказка: «Расставьте по порядку кнопками ↑ ↓».
- Запрет перевыбора: черновик + «Ответить».

**Разбор (`Finished.tsx`, `AttemptDetail.tsx`, `reportImage.ts`):**
- Соответствие: по строке на левое — `Франция → Рим ✗` (цвет «неверно») и, если `key` есть и неверно, «верно: Париж»; верные — `✓`.
- Порядок: «Ваш порядок: 1/3, 1/4, 1/2» и, если неверно и есть `key`, «Верный: 1/4, 1/3, 1/2» (тексты через `mathToPlain` для JPG; в HTML — `MathText`).
- `reportImage.ts`: те же строки, через функции раскладки из этапа 2.

**Предпросмотр (`Preview.tsx`):** соответствие — те же буквы-кнопки (локальное состояние), порядок — перемешанный один раз при открытии вопроса, кнопки ↑↓.

**Проверка:** devserver — добавить в `demo_test()` вопрос `matching` (3 пары + 1 лишний) и `ordering` (3 элемента); сквозной сценарий: верные ответы → полный балл; неверная пара → 0 за вопрос, в «По вопросам» на пульте (заглушка) — частая ошибка. Снимки телефона 390×844. Коммит «Соответствие и порядок на телефоне и в разборе».

---

### Task 7: Быстрый ввод соответствия

**Files:** Modify `apps/desktop/src/quickInput.ts`, `apps/desktop/src/quickInput.test.ts`, `apps/desktop/src/components/QuickInput.tsx` (подсказка).

Правило: если **все** строки вариантов блока содержат ` = ` (пробел, равно, пробел) или начинаются с `= ` — это соответствие: `Франция = Париж` → пара; `= Лондон` → лишний вариант.

```ts
  it("соответствие через «=»", () => {
    const [p] = parseQuickInput(`Сопоставьте столицы
Франция = Париж
Италия = Рим
= Лондон`);
    expect(p.question.type).toBe("matching");
    expect(matchingData(p.question).pairs.map((x) => [x.left, x.right])).toEqual([["Франция", "Париж"], ["Италия", "Рим"]]);
    expect(matchingData(p.question).extras.map((x) => x.text)).toEqual(["Лондон"]);
  });
```

Порядок в быстром вводе **не делаем** (нет однозначной записи; YAGNI).

Коммит «Быстрый ввод: соответствие».

---

### Task 8: Итог этапа

Финальные команды из плана этапа 1; `docs/CONSTRUCTOR.md` — этап 3 «Сделано», решение «один правый — одному левому» и «порядок в быстром вводе не поддерживается». Коммит «Этап 3 конструктора: соответствие и порядок».
