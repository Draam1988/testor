// Пометка под результатом: «До «4» не хватило 2 правильных ответа».
// Числа считает сервер (NextGrade), здесь только русский текст.
import type { NextGrade } from "@testor/shared";

function plural(n: number, one: string, few: string, many: string): string {
  const m10 = n % 10;
  const m100 = n % 100;
  if (m10 === 1 && m100 !== 11) return one;
  if (m10 >= 2 && m10 <= 4 && (m100 < 12 || m100 > 14)) return few;
  return many;
}

/** «До «4» не хватило 2 правильных ответа» или, при разных баллах у вопросов, «…0,5 балла». */
export function formatNextGrade(hint: NextGrade): string {
  if (hint.missingAnswers !== null) {
    const n = hint.missingAnswers;
    const word = n === 1 ? "правильного ответа" : plural(n, "", "правильных ответа", "правильных ответов");
    return `До «${hint.grade}» не хватило ${n} ${word}`;
  }
  const pts = hint.missingPoints;
  const formatted = Number.isInteger(pts) ? String(pts) : pts.toFixed(1).replace(".", ",");
  const word = Number.isInteger(pts) && pts === 1 ? "балла" : "баллов";
  return `До «${hint.grade}» не хватило ${formatted} ${word}`;
}
