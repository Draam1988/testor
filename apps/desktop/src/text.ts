// Русские подписи после чисел.

/** Склонение после числа: plural(2, ["вопрос", "вопроса", "вопросов"]) → «вопроса». */
export function plural(n: number, [one, few, many]: [string, string, string]): string {
  const m10 = n % 10;
  const m100 = n % 100;
  if (!Number.isInteger(n)) return few;
  if (m10 === 1 && m100 !== 11) return one;
  if (m10 >= 2 && m10 <= 4 && (m100 < 12 || m100 > 14)) return few;
  return many;
}

/** «3 вопроса», «1 балл», «5 учеников». */
export const count = (n: number, forms: [string, string, string]) =>
  `${Number.isInteger(n) ? n : String(n).replace(".", ",")} ${plural(n, forms)}`;

export const QUESTIONS: [string, string, string] = ["вопрос", "вопроса", "вопросов"];
export const POINTS: [string, string, string] = ["балл", "балла", "баллов"];
export const STUDENTS: [string, string, string] = ["ученик", "ученика", "учеников"];
/** После «для»: «для 1 ученика», «для 3 учеников». */
export const STUDENTS_GEN: [string, string, string] = ["ученика", "учеников", "учеников"];
/** Напоминания учителя («Проснись!»): «1 предупреждение», «2 предупреждения», «5 предупреждений». */
export const WARNINGS: [string, string, string] = ["предупреждение", "предупреждения", "предупреждений"];

/** Строка подсказки из журнала: «решили 23 % (7 из 30) · 3 работы · последний раз 5Б, 10.10». */
export function historyHint(h: { works: number; answered: number; correct: number; lastAt: number; lastClass: string | null }): string {
  const pct = h.answered ? Math.round((100 * h.correct) / h.answered) : 0;
  const d = new Date(h.lastAt);
  const date = `${String(d.getDate()).padStart(2, "0")}.${String(d.getMonth() + 1).padStart(2, "0")}`;
  const works = h.works === 1 ? "1 работа" : h.works < 5 ? `${h.works} работы` : `${h.works} работ`;
  return `решили ${pct}% (${h.correct} из ${h.answered}) · ${works} · последний раз ${h.lastClass ? `${h.lastClass}, ` : ""}${date}`;
}

export const historyPercent = (h: { answered: number; correct: number }) => (h.answered ? Math.round((100 * h.correct) / h.answered) : null);
