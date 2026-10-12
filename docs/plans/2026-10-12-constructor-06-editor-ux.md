# Этап 6. Удобство редактора — план реализации

> **For Claude:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task.

**Goal:** Отмена и повтор правок теста (Ctrl/Cmd+Z), автосохранение черновика с восстановлением после сбоя, перетаскивание вариантов/пар/элементов внутри вопроса, вставка картинки из буфера во все новые поля, подсказки из журнала у вопросов («решили 23 % · 3 работы»).

**Architecture:** История правок — хук `useHistory` над `TestDoc` в `Editor.tsx` (снимки, объединение набора текста в один шаг). Черновики — JSON-файлы в папке данных программы (`app_data_dir/drafts/`), команды Rust `draft_*`. Перетаскивание — общий хук `useDragReorder` на HTML5 drag-and-drop (вынести из `QuestionList.tsx`, где перетаскивание вопросов **уже работает**; `dragDropEnabled: false` в `tauri.conf.json` уже стоит, поэтому HTML5 DnD работает и в Windows). Подсказки из журнала — команда `question_history`.

**Tech Stack:** React, Rust (serde_json, std::fs), vitest.

**Зависит от:** этапы 1–5 (редакторы всех типов). Можно выполнять и после этапа 3 — тогда задачи про пропуски/развёрнутый ответ пропустить и вернуться к ним.

---

## Что уже есть (не переделывать)
- Перетаскивание **вопросов** в списке слева (`apps/desktop/src/components/QuestionList.tsx`, HTML5 DnD).
- Вставка картинки из буфера в текст вопроса и вариантов (`imageFromClipboard` в `model.ts`, `pasteImage` в `QuestionEditor.tsx`).
- Счётчик правок `rev` / `savedRev` и функция `update(fn)` в `Editor.tsx` — все правки теста идут через неё.

---

### Task 1: История правок `useHistory` + тесты

**Files:** Create `apps/desktop/src/history.ts`, `apps/desktop/src/history.test.ts`.

Чистая логика без React (тестируется в vitest), хук — тонкая обёртка.

**Step 1: Failing tests**

```ts
import { describe, expect, it } from "vitest";
import { History } from "./history";

describe("история правок", () => {
  it("отмена и повтор", () => {
    const h = new History("a");
    h.push("b");
    h.push("c");
    expect(h.undo()).toBe("b");
    expect(h.undo()).toBe("a");
    expect(h.undo()).toBe(null);
    expect(h.redo()).toBe("b");
    h.push("x"); // новая правка обрывает «повтор»
    expect(h.redo()).toBe(null);
  });

  it("набор текста в одном поле — один шаг", () => {
    const h = new History("");
    h.push("П", { group: "q1.text", at: 0 });
    h.push("Пр", { group: "q1.text", at: 300 });
    h.push("При", { group: "q1.text", at: 600 });
    h.push("Привет", { group: "q2.text", at: 900 }); // другое поле — новый шаг
    expect(h.undo()).toBe("При");
    expect(h.undo()).toBe("");
  });

  it("пауза больше секунды — новый шаг", () => {
    const h = new History("");
    h.push("a", { group: "t", at: 0 });
    h.push("ab", { group: "t", at: 1500 });
    expect(h.undo()).toBe("a");
  });

  it("не больше 100 шагов", () => {
    const h = new History(0);
    for (let i = 1; i <= 150; i++) h.push(i);
    let n = 0;
    while (h.undo() !== null) n++;
    expect(n).toBe(100);
  });
});
```

**Step 3: Implementation**

```ts
// История правок теста: отмена / повтор. Набор текста в одном поле объединяется в один шаг.

const LIMIT = 100;
/** Правки одного поля с паузой меньше этой — один шаг отмены. */
const GROUP_MS = 1000;

export interface PushOptions {
  /** Ключ поля (например, `${questionId}.text`); без ключа — всегда отдельный шаг. */
  group?: string;
  at?: number;
}

export class History<T> {
  private past: T[] = [];
  private future: T[] = [];
  private lastGroup: string | undefined;
  private lastAt = 0;

  constructor(private current: T) {}

  get value() {
    return this.current;
  }

  push(next: T, { group, at = Date.now() }: PushOptions = {}) {
    const merge = group !== undefined && group === this.lastGroup && at - this.lastAt < GROUP_MS;
    if (!merge) {
      this.past.push(this.current);
      if (this.past.length > LIMIT) this.past.shift();
    }
    this.current = next;
    this.future = [];
    this.lastGroup = group;
    this.lastAt = at;
  }

  undo(): T | null {
    const prev = this.past.pop();
    if (prev === undefined) return null;
    this.future.push(this.current);
    this.current = prev;
    this.lastGroup = undefined;
    return prev;
  }

  redo(): T | null {
    const next = this.future.pop();
    if (next === undefined) return null;
    this.past.push(this.current);
    this.current = next;
    this.lastGroup = undefined;
    return next;
  }

  get canUndo() {
    return this.past.length > 0;
  }
  get canRedo() {
    return this.future.length > 0;
  }
}
```

**Step 4:** PASS. Коммит «История правок теста».

---

### Task 2: Отмена и повтор в редакторе

**Files:** Modify `apps/desktop/src/screens/Editor.tsx`, `apps/desktop/src/components/QuestionEditor.tsx` (и редакторы типов — передать ключ группы).

- В `Editor.tsx`: `const history = useRef(new History(initialDoc));` `update(fn, group?)` → вычисляет `next = fn(docRef.current)`, `history.current.push(next, { group })`, `setDoc(next)`, `setRev(r => r + 1)`.
- `onChange` у `QuestionEditor` получает второй аргумент `group?: string`; текстовые поля передают `${q.id}.text`, `${q.id}.opt.${o.id}` и т. п.; остальные правки (тип, удаление, перестановки, картинки) — без группы (отдельный шаг).
- Горячие клавиши (в существующем `useEffect` с Cmd/Ctrl+S): `Cmd/Ctrl+Z` — отмена, `Cmd/Ctrl+Shift+Z` и `Ctrl+Y` — повтор. **Перехватывать всегда, даже в полях ввода** (иначе встроенная отмена поля и история теста разойдутся): `e.preventDefault()`.
- После отмены/повтора: `setDoc(value)`, `setRev(r => r + 1)`; если выбранного вопроса больше нет — выбрать ближайший; если отмена вернула удалённый вопрос — выбрать его (сравнить id до/после).
- Кнопки ↶ ↷ в шапке редактора (`editor-actions`, перед «Предпросмотр»), `disabled` по `canUndo/canRedo`, подсказки «Отменить (Cmd/Ctrl+Z)».
- `MathTextInput` (этап 2) перестраивает DOM при внешней смене `value` — после отмены текст обновится; каретка уходит в конец поля — допустимо.

**Проверка вручную (браузер с заглушкой):** набрать текст в вопросе → одна отмена убирает слово целиком (не по букве); удалить вопрос → отмена возвращает его и выделяет; смена типа → отмена возвращает тип и варианты; перетаскивание вопроса → отмена. Коммит «Отмена и повтор в редакторе».

---

### Task 3: Черновики (Rust)

**Files:** Create `apps/desktop/src-tauri/src/drafts.rs`; Modify `lib.rs` (команды), `apps/desktop/src/api.ts`.

```rust
//! Черновики теста: автосохранение несохранённых правок в папку программы.
//! Файл теста не меняется, пока учитель не нажал «Сохранить».

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    /// Путь файла теста или "new:<uuid>" для ещё не сохранённого.
    pub key: String,
    pub title: String,
    pub saved_at: u64,
    pub doc: TestDoc,
}

pub fn save(dir: &Path, draft: &Draft) -> AppResult<()>;      // атомарно: tmp + rename
pub fn load(dir: &Path, key: &str) -> AppResult<Option<Draft>>;
pub fn remove(dir: &Path, key: &str) -> AppResult<()>;
pub fn list_new(dir: &Path) -> AppResult<Vec<DraftInfo>>;      // только key "new:*": { key, title, savedAt }
```

Имя файла — `fnv1a64(key)` в hex + `.json` (без новых зависимостей):

```rust
fn file_name(key: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in key.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}.json")
}
```

Папка — `app.path().app_data_dir()?.join("drafts")` (создать при первом сохранении). Повреждённый файл черновика — игнорировать (как `recent.json`).

Тесты (`tempfile`): сохранить/загрузить/удалить; `list_new` возвращает только новые; два разных пути — разные файлы.

Команды: `draft_save(draft)`, `draft_load(key) -> Option<Draft>`, `draft_remove(key)`, `drafts_new() -> Vec<DraftInfo>`. `api.ts` + `devMock.ts` (в памяти).

Коммит «Черновики тестов: хранение».

---

### Task 4: Автосохранение и восстановление в редакторе

**Files:** Modify `apps/desktop/src/screens/Editor.tsx`, `apps/desktop/src/App.tsx` (открытие редактора), экран библиотеки тестов (`apps/desktop/src/screens/Home.tsx` или где список библиотеки — найти по `libraryList(`).

- Ключ черновика: `path ?? "new:" + draftId` (`draftId` — `uid()` при создании нового теста, хранить в `useRef`). После первого сохранения нового теста: удалить черновик `new:*`, дальше ключ — путь.
- Каждые 5 с, если `dirty` (`rev !== savedRev`) и `rev` изменился с прошлого черновика, — `draftSave({ key, title, savedAt: Date.now(), doc })`. Также при закрытии редактора без сохранения («Не сохранять» — черновик **удалить**: учитель сам отказался).
- После успешного `save()` — `draftRemove(key)` (и старого ключа `new:*`, если был).
- При открытии файла (`Editor` с `initialPath`): `draftLoad(path)`; если черновик есть и `draft.savedAt > doc.updatedAt` — диалог «Есть несохранённые изменения от 14:32 (12 октября). Восстановить?» — «Восстановить» (подставить `draft.doc`, `dirty = true`) / «Удалить черновик».
- Библиотека: блок «Черновики» сверху (если `draftsNew()` не пуст): «Без названия · черновик от 14:32» — открыть (редактор с `doc` черновика, `path = null`, тот же ключ) / удалить.

**Проверка:** в программе (`pnpm dev`): изменить тест, подождать 6 с, закрыть процесс из терминала (Ctrl+C) — при новом открытии теста предложено восстановление. Новый тест без сохранения — в библиотеке «Черновики». Коммит «Автосохранение черновика и восстановление».

---

### Task 5: Перетаскивание внутри вопроса

**Files:** Create `apps/desktop/src/useDragReorder.ts`; Modify `QuestionList.tsx` (перевести на хук), `QuestionEditor.tsx` (варианты), `MatchingEditor.tsx` (пары, лишние), `OrderingEditor.tsx` (элементы), `style.css`.

Хук — вынос существующей логики из `QuestionList.tsx`:

```ts
import { useState } from "react";

/** Перетаскивание строк списка (HTML5 drag-and-drop). Возвращает свойства для строки и её класс. */
export function useDragReorder(onReorder: (from: number, to: number) => void) {
  const [from, setFrom] = useState<number | null>(null);
  const [over, setOver] = useState<number | null>(null);
  const end = () => {
    setFrom(null);
    setOver(null);
  };
  const rowProps = (i: number) => ({
    draggable: true,
    onDragStart: (e: React.DragEvent) => {
      e.dataTransfer.effectAllowed = "move";
      e.dataTransfer.setData("text/plain", String(i));
      setFrom(i);
    },
    onDragOver: (e: React.DragEvent) => {
      if (from === null) return;
      e.preventDefault();
      setOver(i);
    },
    onDrop: (e: React.DragEvent) => {
      e.preventDefault();
      if (from !== null && from !== i) onReorder(from, i);
      end();
    },
    onDragEnd: end,
  });
  const rowClass = (i: number) =>
    [from === i && "dragging", over === i && from !== null && from !== i && (from < i ? "drop-after" : "drop-before")]
      .filter(Boolean)
      .join(" ");
  return { rowProps, rowClass };
}
```

**Важно для полей ввода:** строка с `draggable` мешает выделять текст мышью в поле. Поэтому в вариантах/парах/элементах `draggable` ставится **не на строку, а на ручку** `⋮⋮` слева (новая иконка `grip` в `packages/shared/src/icons.ts`), а `onDragOver/onDrop` — на строку. В хуке разделить: `handleProps(i)` (draggable + dragStart/End) и `rowProps(i)` (dragOver/drop). В `QuestionList` (без полей ввода) — оба на строку, как сейчас.

CSS — переиспользовать классы `drop-before`/`drop-after` из `.qlist` (сделать их общими: линия 2px цветом `var(--accent)` сверху/снизу строки).

Кнопки ↑ ↓ остаются (доступность с клавиатуры).

**Проверка:** перетащить вариант, пару, элемент, лишний вариант; выделение текста мышью в поле работает; отмена (Task 2) возвращает порядок. Коммит «Перетаскивание вариантов, пар и элементов».

---

### Task 6: Вставка картинки из буфера во все поля

**Files:** `MatchingEditor.tsx`, `OrderingEditor.tsx`, `GapPopover.tsx` (варианты пропуска с выбором — **без** картинок: в `<select>` на телефоне картинку не показать; вставка картинки там игнорируется).

Каждый `MathTextInput` в редакторах пар и элементов получает `onPasteImage={(file) => pickImage(file, (id) => …)}` — картинка становится картинкой этой стороны/элемента (как у вариантов). Проверить вручную: скриншот (Cmd+Shift+Ctrl+4 на Mac) → вставка в левую сторону пары → появилась картинка, на телефоне видна. Коммит «Картинки из буфера в парах и элементах».

---

### Task 7: Подсказки из журнала у вопросов (Rust + UI)

**Files:** Modify `apps/desktop/src-tauri/src/history.rs` (или новый `question_history.rs`), `lib.rs`, `apps/desktop/src/api.ts`, `QuestionList.tsx`, `QuestionEditor.tsx`, `packages/shared/src/index.ts`.

```rust
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct QuestionHistory {
    pub question_id: String,
    /// В скольких работах был этот вопрос.
    pub works: u32,
    /// Сколько учеников ответили и сколько — верно (по всем работам).
    pub answered: u32,
    pub correct: u32,
    pub last_at: u64,
    pub last_class: Option<String>,
    /// Вопрос в файле отличается от того, что был в последней работе.
    pub changed: bool,
}

/// По прошлым работам с этим файлом теста.
pub fn question_history(journal: &Journal, path: &str, current: &TestDoc) -> AppResult<Vec<QuestionHistory>>;
```

Реализация: работы, у которых `source_path = path` (запрос к таблице `works`), для каждой — `question_stats(journal, &work)` (есть в `reports.rs`), суммировать по `id` вопроса; `changed` = вопрос из снимка последней работы (`work_doc`) `!=` вопрос из `current` (сравнение `Question: PartialEq`, **без учёта `points`**: сравнить копии с `points = 0`). Класс — через `lesson(work.lesson_id).class_name` (метод `lesson` уже есть в `journal`, используется в `history.rs`).

Тест: две работы с одним файлом (`start_work(..., Some("/t/a.test"), ...)`), ответы — сумма по работам верна; изменённый вопрос → `changed`.

Команда `question_history(path, doc)` — вызывается в `Editor.tsx` при открытии и после сохранения (не на каждую правку); для нового теста (`path = null`) — не вызывается.

**UI:**
- В списке вопросов справа от номера — маленький процент `23%` (цвет: < 30 % — `bad-text`, 30–70 % — `warn-text`, иначе приглушённый); подсказка при наведении «решили 23 % (7 из 30) · 3 работы · последний раз 5Б, 10.10».
- В шапке вопроса (`qedit-head`) — та же строка текстом; при `changed` — «· вопрос изменён после последней работы».
- При < 30 % — строка «Мало кто решает: проверьте правильный ответ».

Коммит «Подсказки из журнала у вопросов».

---

### Task 8: Итог этапа

Финальные команды; ручной чек-лист Task 2, 4, 5 в программе; `docs/CONSTRUCTOR.md` — этап 6 «Сделано» (перетаскивание вопросов было и раньше; варианты пропуска с выбором — без картинок). Коммит «Этап 6 конструктора: удобство редактора».
