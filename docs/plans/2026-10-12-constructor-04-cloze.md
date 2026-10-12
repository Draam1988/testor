# Этап 4. «Пропуски в тексте» — план реализации

> **For Claude:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task.

**Goal:** Новый тип вопроса: текст с пропусками. Пропуск — ввод (несколько верных записей, сравнение как у краткого ответа) или выбор из списка. Учитель выделяет слово и нажимает «Сделать пропуском»; ученик заполняет поля прямо в тексте. Засчитывается, если верны все пропуски.

**Architecture:** `question.text` — задание («Вставьте пропущенные слова»), сам текст с пропусками — `data.passage`, где пропуск — метка `{{id}}`. Настройки пропусков — `data.gaps`. Ответ — `Answer::Map` (id пропуска → текст / id варианта). Редактор — `MathTextInput` из этапа 2, расширенный вторым видом «кубиков» (пропуски).

**Tech Stack:** Rust, React, Preact, vitest.

**Зависит от:** этапы 1–3 (`Answer`, `text_answer_matches`, `MathTextInput`, `QuestionInput.tsx` на телефоне, `parts`/`key` в разборе).

---

## Контракт данных

```jsonc
// type: "cloze", options: []
"text": "Вставьте пропущенные слова",          // может быть пустым, если есть passage
"data": {
  "passage": "Столица Франции — {{g1}}, а $2+2={{g2}}$ нельзя",   // пропуск — {{id}}; ВНЕ формул
  "gaps": [
    { "id": "g1", "kind": "input",  "answers": ["Париж"], "options": [], "correct": null },
    { "id": "g2", "kind": "select", "answers": [], "options": [{ "id": "o1", "text": "4" }, { "id": "o2", "text": "5" }], "correct": "o1" }
  ]
}
// Ответ: { "g1": "париж", "g2": "o1" }
```

Правила:
- Метка пропуска — только вне `$…$` (пропуск внутри формулы не поддерживается; редактор не даёт его вставить).
- Пропуски в `gaps` без метки в `passage` при сохранении удаляются (Task 3); метка без записи в `gaps` — ошибка проверки теста.
- Телефону: `{ "passage": "…", "gaps": [{ "id", "kind", "options": [{id,text}] /* перемешаны у select */ }] }` — без `answers` и `correct`.

---

### Task 1: Разбор текста с пропусками (`@testor/shared`)

**Files:** Modify `packages/shared/src/math.ts` (или новый `packages/shared/src/cloze.ts` + экспорт), Create `apps/desktop/src/cloze.test.ts`.

```ts
export type PassagePart = MathSegment | { kind: "gap"; id: string };

/** Текст с формулами и пропусками {{id}} (пропуски — только вне формул). */
export function splitPassage(s: string): PassagePart[] {
  return splitMath(s).flatMap((p) => {
    if (p.kind === "math") return [p];
    const out: PassagePart[] = [];
    const re = /\{\{([A-Za-z0-9_-]+)\}\}/g;
    let last = 0;
    for (const m of p.value.matchAll(re)) {
      if (m.index! > last) out.push({ kind: "text", value: p.value.slice(last, m.index) });
      out.push({ kind: "gap", id: m[1] });
      last = m.index! + m[0].length;
    }
    if (last < p.value.length) out.push({ kind: "text", value: p.value.slice(last) });
    return out;
  });
}

export const joinPassage = (parts: PassagePart[]) =>
  parts.map((p) => (p.kind === "gap" ? `{{${p.id}}}` : joinMath([p]))).join("");

export const passageGapIds = (s: string) => splitPassage(s).flatMap((p) => (p.kind === "gap" ? [p.id] : []));
```

Тесты: разбор `"А {{g1}} и $x$ {{g2}}."` → `[text, gap g1, text, math, text, gap g2, text]`; `joinPassage(splitPassage(s)) === s`; `{{` внутри формулы не считается пропуском; `passageGapIds`.

**Внимание:** `matchAll` — ES2020; сайт ученика собирается под ES2019 — Vite/esbuild **не** добавляет полифилы. Поэтому в общем коде использовать цикл `re.exec` вместо `matchAll`. (Исправить пример выше при реализации и добавить тест.)

Коммит «Разбор текста с пропусками».

---

### Task 2: Проверка и форма ответа (Rust)

**Files:** Modify `apps/desktop/src-tauri/src/works.rs`; Create (или в `answer_check.rs`) `fn passage_gap_ids(passage: &str) -> Vec<String>` — тот же разбор в Rust (учитывать `$…$` и `\$`, как в TS).

```rust
#[derive(Deserialize, Default, Debug, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct Gap {
    pub id: String,
    /// "input" | "select"
    pub kind: String,
    pub answers: Vec<String>,
    pub options: Vec<Item>,
    pub correct: Option<String>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct ClozeData {
    pub passage: String,
    pub gaps: Vec<Gap>,
}
```

- `QUESTION_KINDS` += `"cloze"`.
- Проверка теста (`cloze_problem`): нет пропусков в `passage` → «нет ни одного пропуска»; метка без настроек → «пропуск без ответа»; `input` без непустых `answers` → «у пропуска не указан верный ответ»; `select` с < 2 вариантами → «у пропуска с выбором нужно минимум 2 варианта»; `select` без `correct` (или `correct` не из `options`) → «у пропуска не отмечен верный вариант». Для `cloze` проверка «нет текста вопроса» смягчается: достаточно непустого `passage`.
- Проверка ответа: все пропуски из `passage` заполнены и верны: `input` → `text_answer_matches(v, &gap.answers, false, None)`; `select` → `v == correct`.
- Форма ответа (`check_answer`): `Answer::Map`; ключи — только id пропусков; для `select` значение — id варианта этого пропуска или пусто; для `input` — не длиннее 100 символов.
- Перемешивание (`shown_order` из этапа 3): для `cloze` вернуть пустой список, а варианты пропусков с выбором перемешивать при выдаче телефону **детерминированно по id попытки** — проще: хранить порядок в `option_order` под ключом `"{qid}/{gapId}"`. Выбрать второе (явное хранение) — `open_attempt` заполняет эти ключи.

Тесты (по образцу этапа 3): верные/неверные ответы, частично заполненные — 0; регистр/ё в `input`; валидация каждого сообщения; форма ответа; `open_attempt` создаёт ключи `"q/g2"`.

Коммит «Пропуски: проверка и форма ответа».

---

### Task 3: Телефону без ответов, разбор, сводка (Rust)

- `public_data` (`works.rs`): `{ passage, gaps: [{ id, kind, options }] }` — `options` в порядке из `option_order["{qid}/{gapId}"]`; без `answers`/`correct`. Тест сервера: в JSON работы нет строки `Париж` и поля `correct`.
- `answer_key`: `{ gapId: "Париж · Paris" | "<текст верного варианта>" }` (для показа; несколько записей — через « · »).
- `parts` в разборе = `public_data`.
- `wrong_answers`: по пропускам — `«Пропуск 1: Лондон»` (номер = порядок в тексте), считать одинаковые вместе (нормализация текста для `input`, текст варианта для `select`).
- Сохранение файла теста (`test_file::save`): удалить из `data.gaps` пропуски без метки в `passage` — **не здесь**, а в окне учителя при правке (Task 5): Rust не должен молча менять данные. В Rust — только проверка (Task 2).

Коммит «Пропуски на телефоне и в разборе».

---

### Task 4: TS-типы, модель, быстрый ввод

**Files:** `packages/shared/src/index.ts`, `apps/desktop/src/model.ts`, `apps/desktop/src/model.test.ts`, `apps/desktop/src/quickInput.ts`, `apps/desktop/src/quickInput.test.ts`.

- Тип `"cloze"`, подпись «Пропуски в тексте»; `ClozeGap`, `ClozeData`, `clozeData(q)`, `ClozeParts`.
- `newQuestion("cloze")` → `text: "Вставьте пропущенные слова"`, `passage: ""`, `gaps: []`.
- `questionIssues` — зеркально Rust.
- `changeType` в `cloze`: текст вопроса становится `passage`, `text` — «Вставьте пропущенные слова»; из `cloze` — `passage` без меток (метки → `____`) становится текстом вопроса.
- `duplicateQuestion` — новые id пропусков **и** замена меток в `passage`.
- **Быстрый ввод:** блок, в тексте которого есть `[[…]]`, — пропуски:
  - `[[Париж]]`, `[[Париж|Paris]]` — ввод с верными записями;
  - `[[*4|5|22]]` — выбор (вариант со `*` — верный);
  - строки вариантов в таком блоке не ожидаются; первая строка блока без `[[` — задание (`text`), остальные строки — `passage` (через `\n`); если `[[` уже в первой строке — `text` = «Вставьте пропущенные слова», весь блок — `passage`.

```ts
  it("пропуски [[…]]", () => {
    const [p] = parseQuickInput(`Столица Франции — [[Париж|Paris]], а 2 + 2 = [[*4|5|22]].`);
    const d = clozeData(p.question);
    expect(p.question.type).toBe("cloze");
    expect(d.gaps.map((g) => [g.kind, g.answers, g.options.map((o) => o.text)])).toEqual([
      ["input", ["Париж", "Paris"], []],
      ["select", [], ["4", "5", "22"]],
    ]);
    expect(d.passage).toMatch(/^Столица Франции — \{\{[\w-]+\}\}, а 2 \+ 2 = \{\{[\w-]+\}\}\.$/);
  });
```

Коммит «Пропуски: модель и быстрый ввод».

---

### Task 5: Редактор пропусков

**Files:** Modify `apps/desktop/src/components/MathTextInput.tsx`; Create `apps/desktop/src/components/ClozeEditor.tsx`, `apps/desktop/src/components/GapPopover.tsx`; Modify `QuestionEditor.tsx`, `style.css`.

**`MathTextInput` — второй вид кубиков** (опция `gaps?: { render(id): string; onOpen(id, anchor: DOMRect) }`):
- `{{id}}` → `<span class="gap-chip" contenteditable="false" data-gap="id">` с подписью (для ввода — первая верная запись, для выбора — текст верного варианта; пусто — «пропуск»).
- Сериализация: `.gap-chip` → `{{id}}`; общий разбор — `splitPassage`/`joinPassage`.

**`ClozeEditor`:**
- Поле «Задание» (`MathTextInput`, однострочное) — это `question.text`.
- Поле «Текст» (`MathTextInput multiline` с пропусками) — `data.passage`.
- Кнопки над текстом: **«Сделать пропуском»** (активна, когда выделен фрагмент текста вне формулы) — выделение заменяется кубиком, новый пропуск `kind: "input", answers: [выделенный текст]`; **«+ Пропуск»** — пустой пропуск в месте каретки; сочетание **Ctrl/Cmd+G** — то же, что «Сделать пропуском».
- Щелчок по кубику → `GapPopover`: переключатель «Ввод / Выбор из списка»; для ввода — список верных записей (как в `ShortAnswerEditor`); для выбора — варианты с радиокнопкой верного, «+ вариант»; кнопка «Удалить пропуск» (кубик заменяется текстом верного ответа).
- После каждой правки `passage` — убрать из `gaps` записи, чьих меток больше нет (в одном месте: функция `syncGaps(data)` в `model.ts` + тест).

**Проверка в браузере:** выделить слово → пропуск; переключить в «Выбор», добавить варианты; удалить пропуск; формулы рядом с пропусками не ломаются; замечания внизу вопроса корректны. Коммит «Конструктор: редактор пропусков».

---

### Task 6: Телефон, предпросмотр, разбор

**Files:** `apps/student/src/QuestionInput.tsx`, `apps/student/src/style.css`, `apps/student/src/Finished.tsx`, `apps/student/src/reportImage.ts`, `apps/desktop/src/components/Preview.tsx`, `apps/desktop/src/components/AttemptDetail.tsx`.

- **Телефон:** задание сверху (как текст вопроса), ниже — абзац `passage`: текст и формулы (`MathText` по частям `splitPassage`), пропуск-ввод — `<input class="gap-input">` шириной по длине самой длинной верной записи **не раскрывая её** (ширина задаётся сервером? нет — сервер ответы не отдаёт; ширина фиксированная 6em, растёт по мере ввода до 100% строки), пропуск-выбор — `<select class="gap-select">` с пустым первым пунктом «—» и вариантами (`mathToPlain`). Ответ — словарь; ввод отправляется как краткий ответ (без мгновенной отправки), выбор — сразу. Подсказка: «Заполните пропуски». Запрет перевыбора: черновик + «Ответить» (доступна, когда заполнены все пропуски). Отвечен = заполнен хотя бы один пропуск (для карты вопросов); при сдаче в сводке «Без ответа» — вопросы, где не заполнено ничего.
- Клавиатура/фокус на iOS: поля в тексте должны иметь `font-size ≥ 16px` (иначе Safari приближает страницу).
- **Разбор:** тот же абзац, где на месте пропуска — ответ ученика зелёным/красным и (если неверно и `key` есть) верный ответ мелко после него: `Лондон (Париж)`. JPG — то же текстом через раскладку этапа 2.
- **Предпросмотр учителя:** те же поля, локальное состояние.

Сквозная проверка через devserver (вопрос `cloze` в `demo_test()` с одним вводом и одним выбором). Снимки. Коммит «Пропуски на телефоне и в разборе».

---

### Task 7: Итог этапа

Финальные команды; `docs/CONSTRUCTOR.md` — этап 4 «Сделано» (пропуск внутри формулы не поддерживается; ширина поля ввода не подсказывает длину ответа). Коммит «Этап 4 конструктора: пропуски в тексте».
