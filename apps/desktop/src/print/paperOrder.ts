// Бумажный вид вопросов: порядок вариантов и ключ ответов. Чистые функции — проверяются в vitest.
import {
  clozeData,
  matchingData,
  orderingData,
  passageGapIds,
  shortData,
  type PartItem,
  type Question,
} from "@testor/shared";

export const LETTERS = "АБВГДЕЖЗИКЛМН";
export const letter = (i: number) => LETTERS[i] ?? String(i + 1);

/** Детерминированный генератор (mulberry32). */
function rng(seed: number) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** Перемешивает детерминированно: тот же seed — тот же порядок. Исходный массив не меняется. */
export function seededShuffle<T>(items: T[], seed: number): T[] {
  const out = items.slice();
  const next = rng(seed);
  for (let i = out.length - 1; i > 0; i--) {
    const j = Math.floor(next() * (i + 1));
    [out[i], out[j]] = [out[j], out[i]];
  }
  return out;
}

const hash = (s: string) => {
  let h = 2166136261;
  for (let i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 16777619);
  return h >>> 0;
};

/** Одинаковые на вид элементы взаимозаменяемы. */
const look = (i: PartItem) => JSON.stringify([i.text.trim().replace(/\s+/g, " "), i.imageId]);

export interface PaperOption extends PartItem {
  letter: string;
  correct?: boolean;
}

export type PaperBody =
  | { kind: "choice"; multiple: boolean; options: PaperOption[] }
  | { kind: "short" }
  | { kind: "matching"; left: (PartItem & { num: number })[]; right: PaperOption[] }
  | { kind: "ordering"; items: PartItem[] }
  | { kind: "cloze" }
  | { kind: "essay" };

/** Что печатается для вопроса; для «порядка» и «соответствия» перемешивание всегда. */
export function paperQuestion(q: Question, seed: number, shuffle: boolean): PaperBody {
  const s = seed * 7919 + hash(q.id);
  switch (q.type) {
    case "single":
    case "multiple":
    case "truefalse": {
      const base = q.options.map((o) => ({ id: o.id, text: o.text, imageId: o.imageId, correct: o.correct }));
      // «Верно / неверно» всегда в порядке «Верно», «Неверно».
      const list = shuffle && q.type !== "truefalse" ? seededShuffle(base, s) : base;
      return { kind: "choice", multiple: q.type === "multiple", options: list.map((o, i) => ({ ...o, letter: letter(i) })) };
    }
    case "short":
      return { kind: "short" };
    case "matching": {
      const d = matchingData(q);
      const rights: PartItem[] = [
        ...d.pairs.map((p) => ({ id: p.id, text: p.right, imageId: p.rightImageId })),
        ...d.extras,
      ];
      return {
        kind: "matching",
        left: d.pairs.map((p, i) => ({ id: p.id, text: p.left, imageId: p.leftImageId, num: i + 1 })),
        right: seededShuffle(rights, s).map((r, i) => ({ ...r, letter: letter(i) })),
      };
    }
    case "ordering": {
      const items = orderingData(q).items;
      const looks = (list: PartItem[]) => list.map(look).join("|");
      let shown = seededShuffle(items, s);
      // Не совпадает с правильным порядком (если элементов больше одного).
      for (let k = 1; looks(shown) === looks(items) && items.length > 1 && k < 10; k++) {
        shown = seededShuffle(items, s + k);
      }
      if (looks(shown) === looks(items)) {
        // Обратный порядок не годится: «А, Б, А» задом наперёд — то же самое. Меняем двух разных соседей.
        const i = items.findIndex((x, k) => k > 0 && look(x) !== look(items[k - 1]));
        shown = [...items];
        if (i > 0) [shown[i - 1], shown[i]] = [shown[i], shown[i - 1]];
      }
      return { kind: "ordering", items: shown };
    }
    case "cloze":
      return { kind: "cloze" };
    case "essay":
      return { kind: "essay" };
  }
}

/** Строка ключа: что должно стоять в ответе на бумажном листе. */
export function answerKey(q: Question, body: PaperBody): string {
  switch (body.kind) {
    case "choice": {
      const right = body.options.filter((o) => o.correct);
      return right.map((o) => (body.options.length && q.type !== "truefalse" ? `${o.letter} (${o.text})` : o.text)).join(", ");
    }
    case "short": {
      const d = shortData(q);
      return d.answers.filter((a) => a.trim()).join(" · ");
    }
    case "matching": {
      const rightLetter = (id: string) => body.right.find((r) => r.id === id)?.letter ?? "?";
      return body.left.map((l) => `${l.num} — ${rightLetter(l.id)}`).join(", ");
    }
    case "ordering": {
      // Номера элементов (как напечатаны), выстроенные в правильном порядке.
      const correct = orderingData(q).items;
      const key = correct.map((c) => body.items.findIndex((i) => i.id === c.id) + 1).join(", ");
      return new Set(correct.map(look)).size < correct.length ? `${key} (одинаковые можно менять местами)` : key;
    }
    case "cloze": {
      const d = clozeData(q);
      return passageGapIds(d.passage)
        .map((id) => d.gaps.find((g) => g.id === id))
        .map((g) =>
          !g
            ? "?"
            : g.kind === "select"
              ? (g.options.find((o) => o.id === g.correct)?.text ?? "?")
              : g.answers.filter((a) => a.trim()).join(" / "),
        )
        .join(" · ");
    }
    case "essay":
      return "проверяет учитель";
  }
}
