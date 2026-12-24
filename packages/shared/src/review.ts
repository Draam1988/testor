// Строки разбора для типов без вариантов: краткий ответ, соответствие, порядок.
// Один набор строк для экрана ученика, окна учителя и картинки-разбора.
import { passageGapIds } from "./cloze";
import { answerChoice, answerText, type ClozeParts, type MatchingParts, type OrderingParts, type QuestionReport } from "./index";

export interface ReviewLine {
  /** Текст с возможными формулами $…$. */
  text: string;
  /** right — верно, wrong — неверно, plain — без оценки (правильность скрыта). */
  state: "right" | "wrong" | "plain";
  note?: string;
}

export function reviewLines(q: QuestionReport): ReviewLine[] {
  const lines: ReviewLine[] = [];
  if (q.type === "short") {
    if (q.given !== null) {
      lines.push({ text: answerText(q.given), state: q.isCorrect ? "right" : "wrong", note: q.isCorrect ? "ваш ответ · верно" : "ваш ответ" });
    }
    if (Array.isArray(q.key) && !q.isCorrect) lines.push({ text: q.key.join(" · "), state: "right", note: "верный" });
  } else if (q.type === "matching" && q.parts) {
    const parts = q.parts as MatchingParts & { results?: Record<string, boolean> };
    const given = q.given && typeof q.given === "object" && !Array.isArray(q.given) ? (q.given as Record<string, string>) : {};
    const key = q.key && !Array.isArray(q.key) ? q.key : null;
    const rightText = (id: string | undefined) => parts.right.find((r) => r.id === id)?.text ?? "";
    parts.left.forEach((l, i) => {
      const chosen = given[l.id];
      // Одинаковые на вид элементы взаимозаменяемы, поэтому верность пары решает сервер.
      const ok = parts.results ? parts.results[l.id] === true : key ? chosen === key[l.id] : null;
      lines.push({
        text: `${i + 1}. ${l.text} → ${rightText(chosen) || "—"}`,
        state: ok === null ? (q.isCorrect ? "right" : "plain") : ok ? "right" : "wrong",
        note: key && !ok ? `верно: ${rightText(key[l.id])}` : undefined,
      });
    });
  } else if (q.type === "essay") {
    if (q.given !== null) {
      lines.push({ text: answerText(q.given), state: "plain" });
      if (q.review) {
        const mark = `Оценка учителя: ${formatNum(q.review.score)} из ${formatNum(q.points)}`;
        lines.push({
          text: q.review.comment ? `${mark} · ${q.review.comment}` : mark,
          state: q.review.score >= q.points ? "right" : q.review.score > 0 ? "plain" : "wrong",
        });
      } else if (q.pending) {
        lines.push({ text: "Ждёт проверки учителем", state: "plain" });
      }
    }
  } else if (q.type === "cloze" && q.parts) {
    const parts = q.parts as ClozeParts & { results?: Record<string, boolean> };
    const given = q.given && typeof q.given === "object" && !Array.isArray(q.given) ? (q.given as Record<string, string>) : {};
    const key = q.key && !Array.isArray(q.key) ? q.key : null;
    passageGapIds(parts.passage).forEach((id, i) => {
      const gap = parts.gaps.find((g) => g.id === id);
      const v = given[id] ?? "";
      const shown = gap?.kind === "select" ? (gap.options.find((o) => o.id === v)?.text ?? "") : v.trim();
      const ok = parts.results ? parts.results[id] : null;
      lines.push({
        text: `Пропуск ${i + 1}: ${shown || "—"}`,
        state: ok === null ? (q.isCorrect ? "right" : "plain") : ok ? "right" : "wrong",
        note: key && ok === false ? `верно: ${key[id] ?? ""}` : undefined,
      });
    });
  } else if (q.type === "ordering" && q.parts) {
    const parts = q.parts as OrderingParts;
    const textOf = (ids: string[]) => ids.map((id) => parts.items.find((i) => i.id === id)?.text ?? "").join(", ");
    const given = answerChoice(q.given);
    if (given.length) {
      lines.push({ text: `Ваш порядок: ${textOf(given)}`, state: q.isCorrect ? "right" : "wrong" });
    }
    if (Array.isArray(q.key) && !q.isCorrect) lines.push({ text: `Верный: ${textOf(q.key)}`, state: "right" });
  }
  return lines;
}

/** Типы, у которых разбор строится из `reviewLines`, а не из вариантов. */
const formatNum = (n: number) => (Number.isInteger(n) ? String(n) : n.toFixed(1).replace(".", ","));

export const hasReviewLines = (type: string) => type === "essay" || type === "short" || type === "matching" || type === "ordering" || type === "cloze";
