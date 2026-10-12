// Модель теста в конструкторе: создание, проверка, картинки.
import { shortData, type AnswerOption, type Asset, type Question, type QuestionType, type TestDoc } from "@testor/shared";

export const uid = () => crypto.randomUUID();

export function newOption(): AnswerOption {
  return { id: uid(), text: "", imageId: null, correct: false };
}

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
    assets: {},
  };
}

/** Копия вопроса с новыми id (картинки общие — они неизменяемы). */
export function duplicateQuestion(q: Question): Question {
  return {
    ...q,
    id: uid(),
    data: { ...q.data },
    options: q.options.map((o) => ({ ...o, id: uid() })),
  };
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
          ? shortData(q)
              .answers.filter((a) => a.trim())
              .map((text) => ({ ...newOption(), text, correct: true }))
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

export function isQuestionEmpty(q: Question): boolean {
  if (q.type === "short") return !q.text.trim() && !q.imageId && shortData(q).answers.every((a) => !a.trim());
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

/** Картинка из буфера обмена (вставка Cmd/Ctrl+V), если она там есть. */
export function imageFromClipboard(e: React.ClipboardEvent): File | null {
  for (const item of Array.from(e.clipboardData.items)) {
    if (item.kind === "file" && item.type.startsWith("image/")) return item.getAsFile();
  }
  return null;
}
