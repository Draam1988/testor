// Модель теста в конструкторе: создание, проверка, картинки.
import {
  clozeData,
  matchingData,
  orderingData,
  passageGapIds,
  shortData,
  splitPassage,
  joinPassage,
  type AnswerOption,
  type Asset,
  type ClozeData,
  type ClozeGap,
  type MatchingData,
  type OrderingData,
  type PartItem,
  type Question,
  type QuestionType,
  type TestDoc,
  type Variant,
  type Work,
} from "@testor/shared";

export const uid = () => crypto.randomUUID();

export function newOption(): AnswerOption {
  return { id: uid(), text: "", imageId: null, correct: false };
}

export const TRUE_FALSE = ["Верно", "Неверно"];

const FRACTIONS = /[½⅓⅔¼¾⅕⅖⅗⅘⅙⅚⅐⅛⅜⅝⅞⅑⅒]/g;
/** Похоже на число: «0,5», «+5», «-3», «1/2», «1 1/2», «1 000,5» (для подсказки «числовой ответ»; проверяет Rust). */
export function looksNumeric(s: string): boolean {
  const t = s
    .replace(/[\u00AD\u034F\u061C\u115F\u1160\u200B-\u200F\u202A-\u202E\u2060-\u2064\u2066-\u2069\u3164\uFE00-\uFE0F\uFEFF\uFFA0]/g, "")
    .replace(/[‐‑‒–—―−]/g, "-")
    .replace(/[⁄∕]/g, "/")
    .replace(FRACTIONS, (c) => ` ${c.normalize("NFKC").replace("⁄", "/")}`)
    .replace(/,/g, ".")
    .replace(/\s+/g, " ")
    .trim()
    .replace(/^(.*\..*)\.$/, "$1")
    .trim()
    .replace(/^[-+] ?/, "");
  if (/^\d{1,3}( \d{3})+(\.\d*)?$/.test(t)) return true;
  const fraction = /^(?:\d+ )?(?:\d+\.?\d*|\.\d+) ?\/ ?(\d+\.?\d*|\.\d+)$/.exec(t);
  return fraction ? Number(fraction[1]) !== 0 : /^(\d+\.?\d*|\.\d+)$/.test(t);
}

export const CLOZE_TASK = "Вставьте пропущенные слова";
export const newGapId = () => "g" + uid().replace(/-/g, "").slice(0, 8);
export const newGap = (patch: Partial<ClozeGap> = {}): ClozeGap => ({
  id: newGapId(),
  kind: "input",
  answers: [""],
  options: [],
  correct: null,
  ...patch,
});

/** Убрать из настроек пропуски, чьих меток в тексте больше нет. */
export function syncGaps(data: ClozeData): ClozeData {
  const ids = new Set(passageGapIds(data.passage));
  return { ...data, gaps: data.gaps.filter((g) => ids.has(g.id)) };
}

/** Текст пропусков без меток: метки → «____». */
export const plainPassage = (passage: string) =>
  joinPassage(splitPassage(passage).map((p) => (p.kind === "gap" ? { kind: "text" as const, value: "____" } : p)));

export const newPartItem = (): PartItem => ({ id: uid(), text: "", imageId: null });
export const newPair = () => ({ id: uid(), left: "", leftImageId: null, right: "", rightImageId: null });

export function newQuestion(type: QuestionType = "single"): Question {
  const base: Question = { id: uid(), type, text: "", imageId: null, points: 1, data: {}, options: [] };
  switch (type) {
    case "truefalse":
      return { ...base, options: TRUE_FALSE.map((text) => ({ ...newOption(), text })) };
    case "short":
      return { ...base, data: { answers: [""], numeric: false, tolerance: null } };
    case "matching": {
      const data: MatchingData = { pairs: [newPair(), newPair(), newPair()], extras: [] };
      return { ...base, data: data as unknown as Record<string, unknown> };
    }
    case "ordering": {
      const data: OrderingData = { items: [newPartItem(), newPartItem(), newPartItem()] };
      return { ...base, data: data as unknown as Record<string, unknown> };
    }
    case "essay":
      return { ...base, data: { maxLength: 2000 } };
    case "cloze": {
      const data: ClozeData = { passage: "", gaps: [] };
      return { ...base, text: CLOZE_TASK, data: data as unknown as Record<string, unknown> };
    }
    default:
      return { ...base, options: [newOption(), newOption(), newOption(), newOption()] };
  }
}

export function newTest(): TestDoc {
  return {
    title: "",
    subject: "",
    author: "",
    gradeLevel: "",
    difficulty: "",
    createdAt: 0,
    updatedAt: 0,
    settings: {},
    questions: [newQuestion()],
    variants: [],
    assets: {},
  };
}

function duplicateData(q: Question): Record<string, unknown> {
  if (q.type === "matching") {
    const d = matchingData(q);
    // Правый у пары имеет id пары: новые id пар — и у левой, и у правой стороны сразу.
    const data: MatchingData = {
      pairs: d.pairs.map((p) => ({ ...p, id: uid() })),
      extras: d.extras.map((x) => ({ ...x, id: uid() })),
    };
    return data as unknown as Record<string, unknown>;
  }
  if (q.type === "ordering") {
    const data: OrderingData = { items: orderingData(q).items.map((i) => ({ ...i, id: uid() })) };
    return data as unknown as Record<string, unknown>;
  }
  if (q.type === "cloze") {
    // Новые id пропусков: метки в тексте заменяются вместе с настройками.
    const d = clozeData(q);
    const fresh = new Map<string, string>(d.gaps.map((g) => [g.id, newGapId()]));
    const passage = joinPassage(
      splitPassage(d.passage).map((p) => (p.kind === "gap" ? { kind: "gap" as const, id: fresh.get(p.id) ?? p.id } : p)),
    );
    const data: ClozeData = {
      passage,
      gaps: d.gaps.map((g) => ({ ...g, id: fresh.get(g.id) ?? g.id, options: g.options.map((o) => ({ ...o })) })),
    };
    return data as unknown as Record<string, unknown>;
  }
  return { ...q.data };
}

/** Копия вопроса с новыми id (картинки общие — они неизменяемы). */
export function duplicateQuestion(q: Question): Question {
  return {
    ...q,
    id: uid(),
    data: duplicateData(q),
    options: q.options.map((o) => ({ ...o, id: uid() })),
  };
}

/** Что у вопроса можно перенести в другой тип: тексты (и картинки) вариантов / левых / элементов / записей. */
function carried(q: Question): { text: string; imageId: string | null; correct: boolean }[] {
  switch (q.type) {
    case "short":
      return shortData(q)
        .answers.filter((a) => a.trim())
        .map((text) => ({ text, imageId: null, correct: true }));
    case "matching":
      return matchingData(q).pairs.map((p) => ({ text: p.left, imageId: p.leftImageId, correct: false }));
    case "ordering":
      return orderingData(q).items.map((i) => ({ text: i.text, imageId: i.imageId, correct: false }));
    case "cloze": {
      const d = clozeData(q);
      return passageGapIds(d.passage)
        .map((id) => d.gaps.find((g) => g.id === id))
        .filter((g): g is ClozeGap => !!g)
        .map((g) => ({
          text: g.kind === "select" ? (g.options.find((o) => o.id === g.correct)?.text ?? "") : (g.answers.find((a) => a.trim()) ?? ""),
          imageId: null,
          correct: true,
        }));
    }
    default:
      return q.options.map((o) => ({ text: o.text, imageId: o.imageId, correct: o.correct }));
  }
}

/** Смена типа: текст, картинка и баллы сохраняются; ответы переносятся, где это имеет смысл. */
export function changeType(q: Question, type: QuestionType): Question {
  if (type === q.type) return q;
  // Из «пропусков» текстом вопроса становится сам текст с «____» на месте пропусков.
  const text = q.type === "cloze" ? plainPassage(clozeData(q).passage) : q.text;
  const keep = { id: q.id, text, imageId: q.imageId, points: q.points };
  const items = carried(q);
  switch (type) {
    case "essay":
      return { ...keep, type, options: [], data: { maxLength: 2000 } };
    case "cloze": {
      const data: ClozeData = { passage: q.text, gaps: [] };
      return { id: q.id, type, text: CLOZE_TASK, imageId: q.imageId, points: q.points, options: [], data: data as unknown as Record<string, unknown> };
    }
    case "short": {
      const right = q.type === "short" ? [] : items.filter((o) => o.correct && o.text.trim()).map((o) => o.text.trim());
      const answers = right.length ? right : [""];
      return { ...keep, type, options: [], data: { answers, numeric: right.length > 0 && right.every(looksNumeric), tolerance: null } };
    }
    case "truefalse":
      return { ...keep, type, data: {}, options: TRUE_FALSE.map((text) => ({ ...newOption(), text })) };
    case "matching": {
      const pairs = items.map((o) => ({ ...newPair(), left: o.text, leftImageId: o.imageId }));
      while (pairs.length < 3) pairs.push(newPair());
      const data: MatchingData = { pairs, extras: [] };
      return { ...keep, type, options: [], data: data as unknown as Record<string, unknown> };
    }
    case "ordering": {
      const list = items.map((o) => ({ ...newPartItem(), text: o.text, imageId: o.imageId }));
      while (list.length < 3) list.push(newPartItem());
      const data: OrderingData = { items: list };
      return { ...keep, type, options: [], data: data as unknown as Record<string, unknown> };
    }
    default: {
      let options: AnswerOption[] = items.map((o) => ({ ...newOption(), text: o.text, imageId: o.imageId, correct: o.correct }));
      while (options.length < 2) options = [...options, newOption()];
      if (type === "single") {
        const first = options.findIndex((o) => o.correct);
        options = options.map((o, i) => ({ ...o, correct: i === first }));
      }
      return { ...keep, type, data: {}, options };
    }
  }
}

export function toggleCorrect(q: Question, optionId: string): Question {
  return {
    ...q,
    options: q.options.map((o) =>
      q.type !== "multiple"
        ? { ...o, correct: o.id === optionId }
        : o.id === optionId
          ? { ...o, correct: !o.correct }
          : o,
    ),
  };
}

// ── Варианты теста ───────────────────────────────────────────────────────

export const newVariantId = () => "v" + uid().replace(/-/g, "").slice(0, 8);

/** Есть ли у теста несколько вариантов. */
export const hasVariants = (doc: TestDoc) => doc.variants.length >= 2;

/** Вопросы варианта в его порядке; если вариантов нет — все вопросы. */
export function variantQuestions(doc: TestDoc, variantId: string | null): Question[] {
  if (!hasVariants(doc)) return doc.questions;
  const v = doc.variants.find((x) => x.id === variantId) ?? doc.variants[0];
  return v.questionIds.map((id) => doc.questions.find((q) => q.id === id)).filter((q): q is Question => !!q);
}

/** Тест глазами редактора: только вопросы выбранного варианта (остальное — как есть). */
export const viewOfVariant = (doc: TestDoc, variantId: string | null): TestDoc =>
  hasVariants(doc) ? { ...doc, questions: variantQuestions(doc, variantId) } : doc;

/** Обратная операция: правки вида (вопросы, картинки, паспорт теста) возвращаются в полный тест. */
export function mergeVariantView(full: TestDoc, variantId: string | null, view: TestDoc): TestDoc {
  if (!hasVariants(full)) return { ...view, variants: full.variants };
  const current = full.variants.find((v) => v.id === variantId) ?? full.variants[0];
  const variants = full.variants.map((v) => (v.id === current.id ? { ...v, questionIds: view.questions.map((q) => q.id) } : v));
  // Общий список — по порядку вариантов: сначала вопросы первого, потом второго…
  const byId = new Map<string, Question>();
  for (const q of full.questions) byId.set(q.id, q);
  for (const q of view.questions) byId.set(q.id, q);
  const questions = variants.flatMap((v) => v.questionIds.map((id) => byId.get(id)).filter((q): q is Question => !!q));
  return { ...view, variants, questions };
}

/**
 * Ставит картинку в вопрос текущего теста одной правкой. Вопроса уже нет или `attach` его не изменил —
 * тест прежний: лишняя картинка в файл не попадёт.
 */
export function attachImage(doc: TestDoc, questionId: string, asset: Asset, attach: (q: Question, imageId: string) => Question): TestDoc {
  const question = doc.questions.find((q) => q.id === questionId);
  const id = uid();
  const next = question && attach(question, id);
  if (!next || next === question || !JSON.stringify(next).includes(id)) return doc;
  return { ...doc, assets: { ...doc.assets, [id]: asset }, questions: doc.questions.map((q) => (q.id === questionId ? next : q)) };
}

/** Буква сочетания клавиш в любой раскладке: в русской на клавише Z — «я». */
export const shortcutLetter = (e: { key: string; code: string }) =>
  /^[a-z]$/i.test(e.key) ? e.key.toLowerCase() : e.code.replace(/^Key/, "").toLowerCase();

const variantName = (n: number) => `Вариант ${n}`;

/** Имя нового варианта: по порядку, но не занятое — после удаления номера идут с пропуском. */
function freeVariantName(variants: Variant[]): string {
  let n = variants.length + 1;
  while (variants.some((v) => v.name.trim() === variantName(n))) n += 1;
  return variantName(n);
}

/** Вставленный текст: формулы `$x^2$` — отдельно. «$5 и $7» — цены, а не формула: остаются текстом. */
export function pastedParts(text: string): { kind: "text" | "math"; value: string }[] {
  const out: { kind: "text" | "math"; value: string }[] = [];
  let last = 0;
  const pair = /\$\$([^$\n]+)\$\$|\$([^$\n]+)\$/g;
  for (let m = pair.exec(text); m; m = pair.exec(text)) {
    // Внутри $$…$$ пробелы по краям обычны, у одиночных долларов они выдают цену.
    const latex = m[1]?.trim() ?? m[2];
    // Русские буквы — только в индексах, подписях и названиях функций: `S_{бок}`, `S_б`, `\text{см}`.
    const bare = latex.replace(/([_^]|\\(text|mathrm|operatorname)\w*\*?)\s*\{[^{}]*\}|[_^][а-яё]/gi, "");
    // «$5; $7;$9»: цена, за которой снова цена. Но `10$^2$3` и `2$\times$3` — формулы между числами.
    const prices = /^\d/.test(latex) && /\d/.test(text[m.index + m[0].length] ?? "");
    const formula = latex !== "" && text[m.index - 1] !== "\\" && latex === latex.trim() && !/[-–—−+=*/,;:(]$/.test(latex) && !/[а-яё]/i.test(bare) && !prices;
    if (!formula) {
      // Второй доллар мог открывать настоящую формулу: «$5 и $x$».
      pair.lastIndex = m.index + m[0].length - 1;
      continue;
    }
    if (m.index > last) out.push({ kind: "text", value: text.slice(last, m.index) });
    out.push({ kind: "math", value: latex });
    last = m.index + m[0].length;
  }
  if (last < text.length) out.push({ kind: "text", value: text.slice(last) });
  return out;
}

/** Разворачивает тест без вариантов в один именованный вариант (перед добавлением второго). */
function withBaseVariant(doc: TestDoc): Variant[] {
  return hasVariants(doc) ? doc.variants : [{ id: newVariantId(), name: variantName(1), questionIds: doc.questions.map((q) => q.id) }];
}

/** Новый пустой вариант — с одним пустым вопросом. Возвращает тест и id нового варианта. */
export function addVariant(doc: TestDoc): { doc: TestDoc; id: string } {
  const variants = withBaseVariant(doc);
  const q = newQuestion();
  const v: Variant = { id: newVariantId(), name: freeVariantName(variants), questionIds: [q.id] };
  return { doc: { ...doc, variants: [...variants, v], questions: [...doc.questions, q] }, id: v.id };
}

/** Копия варианта со всеми вопросами (новые id) — чтобы не писать вариант с нуля. */
export function duplicateVariant(doc: TestDoc, variantId: string | null): { doc: TestDoc; id: string } {
  const variants = withBaseVariant(doc);
  const source = variants.find((x) => x.id === variantId) ?? variants[0];
  const copies = variantQuestions({ ...doc, variants }, source.id).map((q) => duplicateQuestion(q));
  const v: Variant = { id: newVariantId(), name: freeVariantName(variants), questionIds: copies.map((q) => q.id) };
  return { doc: { ...doc, variants: [...variants, v], questions: [...doc.questions, ...copies] }, id: v.id };
}

export function renameVariant(doc: TestDoc, variantId: string, name: string): TestDoc {
  return { ...doc, variants: doc.variants.map((v) => (v.id === variantId ? { ...v, name } : v)) };
}

/** Удаляет вариант вместе с его вопросами; остался один — тест снова «без вариантов». */
export function deleteVariant(doc: TestDoc, variantId: string): TestDoc {
  const gone = new Set(doc.variants.find((v) => v.id === variantId)?.questionIds ?? []);
  const variants = doc.variants.filter((v) => v.id !== variantId);
  return { ...doc, variants: variants.length >= 2 ? variants : [], questions: doc.questions.filter((q) => !gone.has(q.id)) };
}

export function move<T>(list: T[], from: number, to: number): T[] {
  if (to < 0 || to >= list.length || from === to) return list;
  const next = list.slice();
  const [item] = next.splice(from, 1);
  next.splice(to, 0, item);
  return next;
}

// ── Проверка ─────────────────────────────────────────────────────────────

export function questionIssues(q: Question): string[] {
  const issues: string[] = [];
  if (q.type !== "cloze" && !q.text.trim() && !q.imageId) issues.push("Нет текста вопроса");
  if (q.type === "short") {
    const d = shortData(q);
    const filled = d.answers.filter((a) => a.trim());
    if (!filled.length) issues.push("Не указан верный ответ");
    else if (d.numeric && !d.exact && !filled.every(looksNumeric)) issues.push("Числовой ответ записан не числом");
  } else if (q.type === "matching") {
    const d = matchingData(q);
    const blank = (t: string, i: string | null) => !t.trim() && !i;
    if (d.pairs.length < 2) issues.push("Нужно минимум 2 пары");
    if (d.pairs.some((p) => blank(p.left, p.leftImageId) || blank(p.right, p.rightImageId))) issues.push("Есть пустая сторона пары");
    if (d.extras.some((x) => blank(x.text, x.imageId))) issues.push("Есть пустой лишний вариант");
  } else if (q.type === "essay") {
    // Только текст вопроса и баллы.
  } else if (q.type === "cloze") {
    const d = clozeData(q);
    const ids = passageGapIds(d.passage);
    if (!ids.length) issues.push("Нет ни одного пропуска");
    for (const id of ids) {
      const g = d.gaps.find((x) => x.id === id);
      if (!g) issues.push("Пропуск без ответа");
      else if (g.kind === "select") {
        if (g.options.length < 2) issues.push("У пропуска с выбором нужно минимум 2 варианта");
        else if (g.options.some((o) => !o.text.trim() && !o.imageId)) issues.push("Есть пустой вариант пропуска");
        else if (!g.options.some((o) => o.id === g.correct)) issues.push("У пропуска не отмечен верный вариант");
      } else if (!g.answers.some((a) => a.trim())) issues.push("У пропуска не указан верный ответ");
    }
  } else if (q.type === "ordering") {
    const items = orderingData(q).items;
    if (items.length < 2) issues.push("Нужно минимум 2 элемента");
    if (items.some((i) => !i.text.trim() && !i.imageId)) issues.push("Есть пустой элемент");
  } else {
    if (q.options.length < 2) issues.push("Нужно минимум 2 варианта ответа");
    if (q.options.some((o) => !o.text.trim() && !o.imageId)) issues.push("Есть пустой вариант ответа");
    if (!q.options.some((o) => o.correct)) issues.push("Не отмечен правильный ответ");
  }
  if (!(q.points > 0)) issues.push("Баллы должны быть больше нуля");
  return issues;
}

export function isQuestionEmpty(q: Question): boolean {
  if (q.type === "short") return !q.text.trim() && !q.imageId && shortData(q).answers.every((a) => !a.trim());
  if (q.type === "matching") {
    const d = matchingData(q);
    return (
      !q.text.trim() &&
      !q.imageId &&
      d.pairs.every((p) => !p.left.trim() && !p.right.trim() && !p.leftImageId && !p.rightImageId) &&
      d.extras.length === 0
    );
  }
  if (q.type === "cloze") return !clozeData(q).passage.trim() && !q.imageId;
  if (q.type === "essay") return !q.text.trim() && !q.imageId;
  if (q.type === "ordering") {
    return !q.text.trim() && !q.imageId && orderingData(q).items.every((i) => !i.text.trim() && !i.imageId);
  }
  return !q.text.trim() && !q.imageId && q.options.every((o) => !o.text.trim() && !o.imageId);
}

export const totalPoints = (doc: TestDoc) => doc.questions.reduce((s, q) => s + (q.points || 0), 0);

// ── Картинки ─────────────────────────────────────────────────────────────

/** Картинки больше этого размера по длинной стороне уменьшаются — телефонам хватит. */
const MAX_SIDE = 1600;
/** Небольшие файлы подходящих форматов сохраняются без перекодирования. */
const KEEP_AS_IS_BYTES = 300_000;
const KEEP_AS_IS_TYPES = ["image/png", "image/jpeg", "image/gif", "image/webp"];

export const assetSrc = (a: Asset) => `data:${a.mime};base64,${a.data}`;

export async function imageToAsset(file: Blob): Promise<Asset> {
  if (!file.type.startsWith("image/")) throw new Error("Это не картинка");
  const img = await loadImage(file);
  const scale = Math.min(1, MAX_SIDE / Math.max(img.naturalWidth, img.naturalHeight));

  if (scale === 1 && file.size <= KEEP_AS_IS_BYTES && KEEP_AS_IS_TYPES.includes(file.type)) {
    return { mime: file.type, data: await blobToBase64(file) };
  }

  const canvas = document.createElement("canvas");
  canvas.width = Math.round(img.naturalWidth * scale);
  canvas.height = Math.round(img.naturalHeight * scale);
  const ctx = canvas.getContext("2d")!;
  ctx.fillStyle = "#fff"; // прозрачный фон PNG → белый в JPEG
  ctx.fillRect(0, 0, canvas.width, canvas.height);
  ctx.drawImage(img, 0, 0, canvas.width, canvas.height);
  const blob = await new Promise<Blob>((resolve, reject) =>
    canvas.toBlob((b) => (b ? resolve(b) : reject(new Error("Не удалось обработать картинку"))), "image/jpeg", 0.85),
  );
  return { mime: "image/jpeg", data: await blobToBase64(blob) };
}

function loadImage(file: Blob): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const url = URL.createObjectURL(file);
    const img = new Image();
    img.onload = () => {
      URL.revokeObjectURL(url);
      resolve(img);
    };
    img.onerror = () => {
      URL.revokeObjectURL(url);
      reject(new Error("Не удалось открыть картинку"));
    };
    img.src = url;
  });
}

function blobToBase64(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result).split(",", 2)[1] ?? "");
    reader.onerror = () => reject(reader.error);
    reader.readAsDataURL(blob);
  });
}

/** Ученикам откроется хотя бы балл. */
export const givesResult = (w: Work) => w.settings.results !== "never";
/** Результаты откроет кнопка на пульте, и учитель её ещё не нажал. */
export const awaitsRelease = (w: Work) => w.settings.results === "manual" && !w.resultsReleasedAt;
/** Ученики этой работы увидят на телефоне разбор с верными ответами. */
export const givesReview = (w: Work) => w.settings.showCorrect && w.settings.results !== "never";

/** Картинка из буфера обмена (вставка Cmd/Ctrl+V), если она там есть. */
export function imageFromClipboard(e: React.ClipboardEvent): File | null {
  for (const item of Array.from(e.clipboardData.items)) {
    if (item.kind === "file" && item.type.startsWith("image/")) return item.getAsFile();
  }
  return null;
}
