# Этап 2. Формулы: редактор «как в Ворде» и показ везде — план реализации

> **For Claude:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task.

**Goal:** Учитель вставляет формулы в текст вопроса и вариантов через визуальный редактор (Alt+= или кнопка ∑), формула стоит в тексте «кубиком»; везде — на телефоне, в разборе, в JPG-разборе, на пульте и в предпросмотре — формулы показаны одинаково, без интернета.

**Architecture:** Формула хранится внутри обычной строки в записи LaTeX между `$…$` (`Найдите $\frac{1}{2}+\frac{1}{4}$`), литеральный доллар — `\$`. Разбор строки на текст и формулы — чистые функции в `@testor/shared` (`math.ts`). Показ — новый пакет `@testor/math`: LaTeX → SVG через MathJax 3 (`mathjax-full`, вывод SVG без шрифтов, `liteAdaptor` — работает без DOM), загружается лениво только когда в тексте есть `$`. Редактирование — MathLive (`<math-field>`, только окно учителя) во всплывающем окне; поле текста с формулами — свой `contenteditable` с нередактируемыми «кубиками».

**Tech Stack:** `mathjax-full@3.2.2` (показ), `mathlive@0.110.0` (редактор), React (учитель), Preact (телефон), canvas (JPG-разбор), vitest.

**Зависит от:** этап 1 (`docs/plans/2026-10-12-constructor-01-types-short-answer.md`) — используются `QUESTION_TYPES`, новый `QuestionEditor`, `Finished.tsx`/`reportImage.ts` с кратким ответом.

---

## Перед началом

- Прочитать раздел «Перед началом» плана этапа 1 (команды, ловушка мьютекса, коммиты по-русски).
- **Версии зависимостей** — точно эти (проверены на дату плана; более новые не брать без проверки, правило проекта: версии старше двух недель): `mathjax-full@3.2.2`, `mathlive@0.110.0`.
- **Сайт ученика** собирается под Safari iOS 15 (`apps/student/vite.config.ts`: `target: ["es2019","safari13"]`). Нельзя: `color-mix`, `:has`, `structuredClone`, `Array.prototype.at`, top-level await в коде ученика.
- Формулы в «кратком ответе» (верные записи) **не делаем**: ученик всё равно вводит обычный текст (`3/4`). Это уточнение к `docs/CONSTRUCTOR.md` — отметить там.

## Формат хранения (контракт для всех задач)

- Строка = текст с вкраплениями `$<latex>$`. Пример: `Чему равно $\frac{1}{2}+\frac{1}{4}$?`.
- `\$` в тексте — буквальный знак доллара. Внутри формулы `\$` — тоже часть LaTeX (MathLive так пишет доллар).
- Незакрытый `$` — это просто текст (`5$` → «5$»).
- Пустая формула `$$` — пропускается при разборе.
- Перевод строки `\n` — как сейчас (вопрос может быть многострочным).

---

### Task 1: Разбор строки на текст и формулы (`@testor/shared`)

**Files:**
- Create: `packages/shared/src/math.ts`
- Modify: `packages/shared/src/index.ts` (в конце: `export * from "./math";`)
- Create: `apps/desktop/src/math.test.ts` (vitest живёт в `apps/desktop`)

**Step 1: Failing tests**

```ts
import { describe, expect, it } from "vitest";
import { hasMath, joinMath, mathToPlain, splitMath } from "@testor/shared";

describe("формулы в тексте", () => {
  it("делит на текст и формулы", () => {
    expect(splitMath("Найдите $\\frac{1}{2}$ и $x^2$.")).toEqual([
      { kind: "text", value: "Найдите " },
      { kind: "math", value: "\\frac{1}{2}" },
      { kind: "text", value: " и " },
      { kind: "math", value: "x^2" },
      { kind: "text", value: "." },
    ]);
  });

  it("экранированный и незакрытый доллар — текст", () => {
    expect(splitMath("Цена 5\\$ и 3$")).toEqual([{ kind: "text", value: "Цена 5$ и 3$" }]);
    expect(splitMath("$$")).toEqual([]);
    expect(splitMath("$a\\$b$")).toEqual([{ kind: "math", value: "a\\$b" }]);
  });

  it("сборка обратно — без потерь", () => {
    for (const s of ["Найдите $\\frac{1}{2}$ и $x^2$.", "Цена 5\\$", "a\nb $y$"]) {
      expect(joinMath(splitMath(s))).toBe(s);
    }
    expect(joinMath([{ kind: "text", value: "5$" }])).toBe("5\\$");
  });

  it("признак и текстовая замена", () => {
    expect(hasMath("1/2")).toBe(false);
    expect(hasMath("$x$")).toBe(true);
    expect(mathToPlain("Найдите $\\frac{1}{2}$")).toBe("Найдите (1)/(2)");
  });
});
```

**Step 2:** `pnpm --filter @testor/desktop test` → FAIL (нет экспорта).

**Step 3: Implementation** (`packages/shared/src/math.ts`):

```ts
// Формулы внутри текста теста: «Найдите $\frac{1}{2}$». Литеральный доллар — «\$».

export type MathSegment = { kind: "text"; value: string } | { kind: "math"; value: string };

/** Есть ли в строке формула (быстрая проверка, чтобы не грузить библиотеку формул зря). */
export const hasMath = (s: string) => splitMath(s).some((p) => p.kind === "math");

export function splitMath(s: string): MathSegment[] {
  const out: MathSegment[] = [];
  let text = "";
  let i = 0;
  while (i < s.length) {
    const c = s[i];
    if (c === "\\" && s[i + 1] === "$") {
      text += "$";
      i += 2;
      continue;
    }
    if (c === "$") {
      const end = findClosing(s, i + 1);
      if (end >= 0) {
        if (text) out.push({ kind: "text", value: text });
        text = "";
        const latex = s.slice(i + 1, end);
        if (latex.trim()) out.push({ kind: "math", value: latex });
        i = end + 1;
        continue;
      }
    }
    text += c;
    i++;
  }
  if (text) out.push({ kind: "text", value: text });
  return out;
}

/** Закрывающий «$» (не экранированный) или −1. */
function findClosing(s: string, from: number): number {
  for (let i = from; i < s.length; i++) {
    if (s[i] === "\\") i++;
    else if (s[i] === "$") return i;
  }
  return -1;
}

export const joinMath = (parts: MathSegment[]) =>
  parts.map((p) => (p.kind === "math" ? `$${p.value}$` : p.value.replace(/\$/g, "\\$"))).join("");

/** Текст без разметки — для списков, заголовков окон и подсказок: \frac{a}{b} → (a)/(b). */
export function mathToPlain(s: string): string {
  return splitMath(s)
    .map((p) =>
      p.kind === "text"
        ? p.value
        : p.value
            .replace(/\\[dt]?frac\{([^{}]*)\}\{([^{}]*)\}/g, "($1)/($2)")
            .replace(/\\sqrt\{([^{}]*)\}/g, "√($1)")
            .replace(/\\(times|cdot)/g, "·")
            .replace(/\\div/g, ":")
            .replace(/\\(le|leq)/g, "≤")
            .replace(/\\(ge|geq)/g, "≥")
            .replace(/\\(ne|neq)/g, "≠")
            .replace(/\\pi/g, "π")
            .replace(/\\left|\\right|[{}]/g, "")
            .replace(/\\,|\\ /g, " ")
            .trim(),
    )
    .join("");
}
```

**Step 4:** test → PASS. **Step 5:** `git commit -m "Формулы в тексте теста: разбор и сборка строки"`.

---

### Task 2: Пакет показа формул `@testor/math` (LaTeX → SVG)

**Files:**
- Create: `packages/math/package.json`, `packages/math/tsconfig.json`, `packages/math/src/index.ts`
- Modify: `apps/desktop/package.json`, `apps/student/package.json` (зависимость `"@testor/math": "workspace:*"`)
- Create: `apps/desktop/src/mathRender.test.ts`

**Step 1:** `packages/math/package.json` (по образцу `packages/shared/package.json`):

```json
{
  "name": "@testor/math",
  "version": "0.1.0",
  "private": true,
  "type": "module",
  "main": "src/index.ts",
  "types": "src/index.ts",
  "exports": { ".": "./src/index.ts" },
  "scripts": { "typecheck": "tsc -p ." },
  "dependencies": { "@testor/shared": "workspace:*", "mathjax-full": "3.2.2" }
}
```

`tsconfig.json` — скопировать из `packages/shared/tsconfig.json`. Затем `pnpm install` из корня.

**Step 2: Failing test** (`apps/desktop/src/mathRender.test.ts`):

```ts
import { describe, expect, it } from "vitest";
import { latexToSvg, mathTextToHtml } from "@testor/math";

describe("показ формул", () => {
  it("LaTeX → SVG без шрифтов", () => {
    const svg = latexToSvg("\\frac{1}{2}");
    expect(svg.startsWith("<svg")).toBe(true);
    expect(svg).toContain("currentColor");
    expect(svg).not.toContain("<text"); // только контуры — шрифты не нужны
  });

  it("ошибка в формуле не роняет показ", () => {
    expect(latexToSvg("\\frac{1}{")).toContain("<svg"); // MathJax рисует красное сообщение
  });

  it("текст с формулами → HTML, текст экранирован", () => {
    const html = mathTextToHtml("a<b $x^2$");
    expect(html).toContain("a&lt;b ");
    expect(html).toContain('<span class="math">');
  });
});
```

**Step 3: Implementation** (`packages/math/src/index.ts`):

```ts
// Показ формул: LaTeX → SVG (MathJax). Контуры вместо шрифтов — одинаково везде, без интернета,
// и годится для рисования на canvas (разбор картинкой) и печати.
import { mathjax } from "mathjax-full/js/mathjax.js";
import { TeX } from "mathjax-full/js/input/tex.js";
import { SVG } from "mathjax-full/js/output/svg.js";
import { liteAdaptor } from "mathjax-full/js/adaptors/liteAdaptor.js";
import { RegisterHTMLHandler } from "mathjax-full/js/handlers/html.js";
import "mathjax-full/js/input/tex/base/BaseConfiguration.js";
import "mathjax-full/js/input/tex/ams/AmsConfiguration.js";
import "mathjax-full/js/input/tex/noundefined/NoUndefinedConfiguration.js";
import { splitMath } from "@testor/shared";

const adaptor = liteAdaptor();
RegisterHTMLHandler(adaptor);
const doc = mathjax.document("", {
  InputJax: new TeX({ packages: ["base", "ams", "noundefined"] }),
  // fontCache: "none" — каждый SVG самодостаточен (нужно для canvas и копирования в печать).
  OutputJax: new SVG({ fontCache: "none" }),
});

const cache = new Map<string, string>();

/** SVG формулы; размеры — в ex, цвет — currentColor (наследует цвет текста). */
export function latexToSvg(latex: string): string {
  let svg = cache.get(latex);
  if (!svg) {
    const node = doc.convert(latex, { display: false });
    svg = adaptor.innerHTML(node); // node — <mjx-container>, внутри — <svg>
    cache.set(latex, svg);
  }
  return svg;
}

const escapeHtml = (s: string) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

/** Текст с формулами → HTML: текст экранирован, формулы — <span class="math"><svg…></span>. */
export function mathTextToHtml(text: string): string {
  return splitMath(text)
    .map((p) => (p.kind === "text" ? escapeHtml(p.value) : `<span class="math">${latexToSvg(p.value)}</span>`))
    .join("");
}
```

Если `adaptor.innerHTML(node)` возвращает не `<svg…>` (версия может оборачивать иначе) — взять `adaptor.outerHTML(adaptor.firstChild(node))`; тест это покажет.

**Step 4:** `pnpm --filter @testor/desktop test` → PASS. `pnpm -r typecheck` (если у `mathjax-full` нет типов для глубоких путей — добавить `packages/math/src/mathjax.d.ts` с `declare module "mathjax-full/js/*";` и типизировать результат вручную).

**Step 5:** коммит: «Пакет показа формул: LaTeX в SVG без шрифтов».

---

### Task 3: Компонент показа `MathText` (учитель и телефон)

**Files:**
- Create: `apps/desktop/src/components/MathText.tsx` (React)
- Create: `apps/student/src/MathText.tsx` (Preact)
- Modify: `apps/desktop/src/style.css`, `apps/student/src/style.css`

Оба компонента одинаковы по смыслу:

```tsx
// apps/desktop/src/components/MathText.tsx
import { useEffect, useState } from "react";
import { hasMath, mathToPlain } from "@testor/shared";

type Render = (text: string) => string;
let renderer: Promise<Render> | null = null;
/** Библиотека формул грузится один раз и только когда формула действительно встретилась. */
const loadRenderer = () => (renderer ??= import("@testor/math").then((m) => m.mathTextToHtml));

/** Текст с формулами. Пока библиотека грузится — текстовая замена формул. */
export function MathText({ text, className }: { text: string; className?: string }) {
  const math = hasMath(text);
  const [html, setHtml] = useState<string | null>(null);
  useEffect(() => {
    if (!math) return;
    let alive = true;
    loadRenderer().then((render) => alive && setHtml(render(text)));
    return () => {
      alive = false;
    };
  }, [text, math]);
  if (!math) return <span className={className}>{text}</span>;
  if (html === null) return <span className={className}>{mathToPlain(text)}</span>;
  return <span className={className} dangerouslySetInnerHTML={{ __html: html }} />;
}
```

Для Preact — то же с `preact/hooks` и `class`. Импорт `@testor/math` динамический → Vite вынесет MathJax в отдельный файл; **проверить** после сборки (`pnpm --filter @testor/student build`): основной `index-*.js` сайта ученика вырос не больше чем на 2 КБ, появился отдельный чанк с MathJax.

CSS (в обоих файлах):

```css
.math svg { display: inline-block; vertical-align: middle; max-width: 100%; }
.math { white-space: nowrap; }
```

(MathJax ставит на `<svg>` свой `vertical-align` атрибутом `style` — он важнее; правило выше — запасное.)

Коммит: «Компонент показа текста с формулами».

---

### Task 4: Формулы везде, где показывается текст теста

**Files (заменить `{q.text}` / `{o.text}` на `<MathText text={…} />`):**
- `apps/student/src/WorkScreen.tsx` — заголовок вопроса (`<h2>`), текст варианта.
- `apps/student/src/Finished.tsx` — `review-q`, варианты.
- `apps/desktop/src/components/Preview.tsx` — `ph-qtext`, варианты.
- `apps/desktop/src/components/AttemptDetail.tsx` — `panel-q-text`, варианты.
- `apps/desktop/src/components/QuestionStats.tsx` — `qstat-text`, варианты; частые ошибки — **без** MathText (это текст ученика).
- `apps/desktop/src/components/QuickInput.tsx` — превью распознанных вопросов.
- `apps/desktop/src/components/QuestionList.tsx:62` — заголовок вопроса в списке: здесь `mathToPlain(q.text)` (узкая колонка, одна строка — SVG там не нужен).

Найти все места: `grep -rn "q\.text\|o\.text" apps/desktop/src apps/student/src` (кроме `value=` в полях ввода, `model.ts`, `quickInput.ts`, тестов, `devMock.ts`).

`WorkScreen.tsx`: `<h2>` сейчас содержит текст напрямую; стало `<h2><MathText text={q.text} /></h2>` — `white-space: pre-wrap` у `h2` сохраняет переводы строк.

**Проверка:** devserver (`cargo run --features devserver --bin devserver`) + в `demo_test()` (`apps/desktop/src-tauri/src/devserver.rs`) поменять текст `q1` на `Чему равно $\frac{1}{2}+\frac{1}{4}$?` и вариант `a` на `$\frac{3}{4}$`. Открыть `http://localhost:8765` в Chrome и в Safari (macOS): формула видна, цвет совпадает с текстом, в выбранном варианте — тоже. Разбор после сдачи — формулы видны. Коммит: «Формулы на телефоне, в разборе, предпросмотре и на пульте».

---

### Task 5: Формулы в разборе картинкой (`reportImage.ts`)

**Files:** Modify `apps/student/src/reportImage.ts`

Сейчас текст рисуется `wrap()` по словам и `ctx.fillText`. Нужно: строка = последовательность «слов» и «формул-картинок», перенос по ширине.

**Шаги:**
1. Перед рисованием (в `renderReportImage`, рядом с `loadImages`) собрать все формулы отчёта (`splitMath` по `q.text` и `o.text`), лениво загрузить `@testor/math`, для каждой получить SVG, **заменить `currentColor` на конкретный цвет** (формула рисуется цветом строки: обычный текст — `C.text`, вариант — его цвет; проще — рисовать формулы цветом `C.text`, а для цветных вариантов строить отдельные картинки по ключу `latex|color`), превратить в `HTMLImageElement` через `data:image/svg+xml;charset=utf-8,` + `encodeURIComponent(svg)`; размеры: атрибуты `width`/`height` SVG в `ex` → пиксели как `ex * fontPx * 0.5`; записать в `svg` явные `width`/`height` в px перед загрузкой.
2. Новая функция `layout(ctx, text, font, maxWidth, color)` → массив строк, строка = массив токенов `{ kind: "word", text, w } | { kind: "img", img, w, h }`; перенос жадный, пробелы между словами сохраняются; формула не разрывается.
3. Новая функция `drawLine(line, x, y)` — слова `fillText`, картинки `drawImage(img, x, y - h * 0.75, w, h)` (базовая линия); высота строки — `max(шаг строки, h + 6)`.
4. Заменить в `draw()` вызовы `wrap(...)` для текста вопроса и вариантов на `layout` + `drawLine`. «Сухой» проход (`dry`) использует ту же раскладку — высота совпадёт.
5. **Запасной путь:** если загрузка SVG-картинки не удалась или `canvas.toBlob` бросает `SecurityError` (старый Safari) — рисовать `mathToPlain(text)` обычным текстом (перерисовать отчёт без картинок формул).

**Проверка:** в devserver демо-тест с формулами (Task 4), сдать, «Сохранить разбор» (в Chrome без `navigator.canShare` — скачивание); открыть JPG: формулы на месте, не налезают на текст. Повторить в Safari macOS. Коммит: «Разбор картинкой: формулы».

---

### Task 6: MathLive — редактор одной формулы

**Files:**
- Modify: `apps/desktop/package.json` — `"mathlive": "0.110.0"`; `pnpm install`.
- Create: `apps/desktop/public/mathlive-fonts/` — скопировать `node_modules/mathlive/fonts/*` (найти: `ls node_modules/.pnpm/mathlive@0.110.0/node_modules/mathlive/fonts`). Шрифты лежат в репозитории (без интернета, без копирования при сборке); при обновлении MathLive — скопировать заново.
- Create: `apps/desktop/src/components/FormulaEditor.tsx`
- Modify: `apps/desktop/src/style.css`

**Настройка MathLive** (в `FormulaEditor.tsx`, один раз при импорте):

```ts
import { MathfieldElement } from "mathlive";

MathfieldElement.fontsDirectory = "/mathlive-fonts";
MathfieldElement.soundsDirectory = null; // без звуков клавиш
```

Для TSX объявить элемент (в `apps/desktop/src/vite-env.d.ts` или рядом):

```ts
declare module "react" {
  namespace JSX {
    interface IntrinsicElements {
      "math-field": React.DetailedHTMLProps<React.HTMLAttributes<HTMLElement>, HTMLElement>;
    }
  }
}
```

**Компонент** — всплывающее окно у курсора:

```tsx
interface Props {
  /** Исходная формула (правка) или "" (новая). */
  latex: string;
  /** Где показать окно — прямоугольник «кубика» или каретки. */
  anchor: DOMRect;
  onDone: (latex: string) => void; // "" — удалить формулу
  onCancel: () => void;
}
```

Поведение:
- при открытии — `<math-field>` с `value = latex`, фокус в нём; `mathVirtualKeyboardPolicy = "manual"` (экранная клавиатура не нужна — у учителя есть настоящая);
- **Enter** или кнопка «Готово» → `onDone(mf.getValue("latex"))`; **Esc** → `onCancel()`; кнопка «Удалить» → `onDone("")`;
- щелчок вне окна = «Готово»;
- **панель кнопок** (каждая — `mf.executeCommand(["insert", X]); mf.focus();`):

| Кнопка | Вставка |
|---|---|
| a/b | `\frac{#@}{#?}` |
| xⁿ | `#@^{#?}` |
| xₙ | `#@_{#?}` |
| √ | `\sqrt{#0}` |
| ⁿ√ | `\sqrt[#?]{#0}` |
| a b/c (смешанное) | `#?\frac{#?}{#?}` |
| × | `\times` |
| : | `\div` |
| · | `\cdot` |
| ± | `\pm` |
| ≤ ≥ ≠ ≈ | `\le` `\ge` `\ne` `\approx` |
| π ° % ∞ ∠ | `\pi` `^{\circ}` `\%` `\infty` `\angle` |
| ( ) | `\left(#0\right)` |
| \|x\| | `\left|#0\right|` |
| система | `\begin{cases}#0\\#?\end{cases}` |

- подсказка внизу окна: «Набирайте как в Word: 1/2 — дробь, ^ — степень, _ — индекс, sqrt — корень. Enter — готово, Esc — отмена».

CSS: окно `.formula-pop` (фон `var(--surface)` или как у `.sheet`, рамка `var(--divider)`, тень, `z-index` выше редактора), `math-field { font-size: 24px; min-width: 320px; }`, панель кнопок — сетка из `.btn btn-ghost` по 36×32. Тёмная тема: MathLive берёт цвет из `color` элемента — задать `math-field { color: var(--text); background: transparent; }`.

**Проверка:** временно показать `FormulaEditor` кнопкой в редакторе (в браузере `npx vite --port 1420`): набрать `1/2` — дробь, `x^2` — степень, кнопки работают, Enter возвращает LaTeX (вывести в консоль). Шрифты грузятся с `/mathlive-fonts/` (вкладка Network, нет запросов наружу). Коммит: «Редактор формулы (MathLive) с панелью кнопок».

---

### Task 7: Поле текста с формулами (`MathTextInput`)

**Files:**
- Create: `apps/desktop/src/components/MathTextInput.tsx`
- Modify: `apps/desktop/src/style.css`

**Контракт:**

```tsx
interface Props {
  value: string;                 // строка с $…$
  onChange: (value: string) => void;
  placeholder?: string;
  multiline?: boolean;           // вопрос — да (Enter = новая строка), вариант — нет
  className?: string;            // чтобы выглядеть как прежний textarea/input
  autoFocus?: boolean;
  onKeyDown?: (e: React.KeyboardEvent) => void; // Enter/Backspace у вариантов (как сейчас)
  onPasteImage?: (file: File) => void;          // картинка из буфера — как сейчас
  dataAttr?: Record<string, string>;            // data-option="…" для фокуса
}
```

**Устройство:**
- `<div contentEditable suppressContentEditableWarning role="textbox" aria-multiline={multiline}>`.
- Содержимое строится из `splitMath(value)`: текст → текстовые узлы (`\n` → `<br>` при `multiline`), формула → `<span class="math-chip" contenteditable="false" data-latex="…">` + SVG из `latexToSvg` (до загрузки библиотеки — `mathToPlain`).
- **Сериализация** (`serialize(root): string`) — обход детей: текстовый узел → его текст; `.math-chip` → `{kind:"math", value: data-latex}`; `<br>` → `\n`; блочные `<div>` (браузер вставляет их на Enter) → `\n` + содержимое; затем `joinMath(segments)`.
- На `input` → `onChange(serialize(root))`. Запомнить последнее отданное значение; **перестраивать DOM только если пришедший `value` отличается от последнего отданного** (иначе прыгает каретка).
- **Вставка:** перехватить `paste`: картинка → `onPasteImage`; иначе вставить `text/plain` через `document.execCommand("insertText", false, text)` (формат и HTML из Word не тащим; `$…$` во вставленном тексте превратится в формулы после следующей перестройки — допустимо: перестроить сразу после вставки).
- **Формулы:**
  - **Alt+=** (и кнопка ∑ рядом с полем) — запомнить `Range` каретки, открыть `FormulaEditor` с `latex = ""` у каретки; `onDone(latex)` → вставить `.math-chip` на место каретки, каретку — после кубика, `onChange`.
  - Щелчок по `.math-chip` → `FormulaEditor` с его `data-latex`; `onDone("")` удаляет кубик.
  - Backspace/Delete рядом с кубиком удаляет его целиком (так делает браузер с `contenteditable=false`; проверить в WebKit — macOS — и Chromium; если в WebKit не удаляет — обработать вручную в `keydown`).
- **Однострочное поле:** Enter не вставляет перевод строки (`preventDefault`), но передаётся в `onKeyDown` — логика вариантов «Enter — следующий вариант» сохраняется.
- **Пустое поле:** плейсхолдер через CSS `.mti:empty::before { content: attr(data-placeholder); color: var(--n500); }`.

**Тест сериализации** — чистые функции вынести и проверить в vitest нельзя без DOM (в проекте нет jsdom). Поэтому: логику сегментов держим в `splitMath/joinMath` (протестировано в Task 1), а DOM-часть проверяем вручную по чек-листу ниже.

**Чек-лист ручной проверки (в браузере, затем в программе `pnpm dev`):**
1. Ввод текста, курсор не прыгает при наборе.
2. Alt+= вставляет формулу в место курсора; текст до и после цел.
3. Щелчок по формуле — правка; «Удалить» — исчезает.
4. Backspace после формулы удаляет её.
5. Многострочный вопрос: Enter — новая строка; сохранение/открытие файла — переносы на месте.
6. Вставка из буфера: текст без оформления; картинка — в слот картинки, как раньше.
7. Отмена браузером (Cmd+Z) не ломает поле (полноценная отмена — этап 6).
8. Тёмная тема: формулы цвета текста.

Коммит: «Поле текста с формулами-кубиками».

---

### Task 8: Формулы в конструкторе

**Files:** Modify `apps/desktop/src/components/QuestionEditor.tsx`, `apps/desktop/src/style.css`

- Текст вопроса: `<textarea className="input qtext-input" …>` → `<MathTextInput multiline className="input qtext-input" …>` (авторазмер по содержимому больше не нужен — `contenteditable` растёт сам; убрать `useLayoutEffect` с подгонкой высоты и `textRef`; `autoFocus` — поставить каретку в конец).
- Текст варианта: `<input className="option-text" …>` → `<MathTextInput className="option-text" dataAttr={{ "data-option": o.id }} onKeyDown={…прежняя логика Enter/Backspace…} onPasteImage={…}>`. Для `truefalse` варианты остаются текстом только для чтения (этап 1).
- Фокус варианта (`document.querySelector('[data-option="…"]')?.focus()`) работает и для `contenteditable` — проверить.
- Кнопка **∑** справа от поля вопроса и в `option-tools` варианта (рядом с картинкой) — открывает редактор формулы в конце поля.
- Подсказка в `options-foot`: добавить «· <kbd>Alt</kbd>+<kbd>=</kbd> — формула».
- Проверка `questionIssues`: пустой вариант — `!o.text.trim()` по-прежнему верно (формула даёт непустую строку).

**Проверка:** чек-лист Task 7 в программе (`pnpm dev`): тест с формулами сохраняется, открывается, запускается; на телефоне формулы видны. Коммит: «Конструктор: формулы в вопросах и вариантах».

---

### Task 9: Быстрый ввод с формулами

**Files:** Modify `apps/desktop/src/quickInput.test.ts`, `apps/desktop/src/components/QuickInput.tsx`

**Step 1: Test:**

```ts
  it("формулы $…$ сохраняются как есть", () => {
    const [p] = parseQuickInput(`Чему равно $\\frac{1}{2}+\\frac{1}{4}$?
*$\\frac{3}{4}$
$\\frac{2}{6}$`);
    expect(p.question.text).toBe("Чему равно $\\frac{1}{2}+\\frac{1}{4}$?");
    expect(p.question.options.map((o) => o.text)).toEqual(["$\\frac{3}{4}$", "$\\frac{2}{6}$"]);
  });
```

**Step 2–4:** скорее всего проходит без изменений кода (маркеры вариантов не задевают `$`). Если нет — поправить `OPTION_MARKER`/`CORRECT_MARK`. В `quick-help` добавить: «**Формулы** — `$\frac{1}{2}$`». В превью (`QuickInput.tsx`) — `MathText` (Task 4). Коммит.

---

### Task 10: Проверка на старых iPhone, вес, итог

1. **Сборка:** `pnpm --filter @testor/student build` — в выводе отдельный чанк с MathJax; основной `index-*.js` не вырос больше чем на 2 КБ. Записать размеры в отчёт коммита.
2. **Совместимость iOS 15:** собранный чанк MathJax не должен содержать синтаксис новее ES2019 — проверить `npx es-check es2019 apps/student/dist/assets/*.js` (`npx --yes es-check@9` — инструмент разработки, в проект не добавлять). Если падает — добавить `@testor/math` в транспиляцию (Vite `build.target` уже `es2019`, обычно достаточно).
3. **Safari:** открыть сайт ученика в Safari macOS (Режим разработчика → «Адаптивный дизайн», iPhone) — формулы, ввод, разбор, JPG.
4. **Если есть реальный iPhone с iOS 15–16** — попросить учителя проверить по QR (не обязательно для завершения этапа, но записать в отчёт).
5. Финальные команды из плана этапа 1 + `pnpm -r typecheck` (новый пакет `packages/math` тоже проходит).
6. `docs/CONSTRUCTOR.md`: этап 2 — «Сделано», уточнение про краткий ответ без формул. Коммит: «Этап 2 конструктора: формулы».
