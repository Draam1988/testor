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
