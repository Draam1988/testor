// Ввод балла за развёрнутый ответ. Правило одно на все окна; окончательно проверяет Rust (works.rs).

/** Балл из поля ввода; null — пусто или так оценить нельзя. Шаг 0,5, а максимум годится любой. */
export function parseReviewScore(text: string, max: number): number | null {
  if (!text.trim()) return null;
  const n = Number(text.replace(",", "."));
  const fits = Number.isFinite(n) && n >= 0 && n <= max && (n === max || Number.isInteger(n * 2));
  return fits ? n : null;
}

export const scoreText = (score: number | null | undefined) => (score == null ? "" : String(score).replace(".", ","));

/** То, что введено, но ещё не сохранено, — по ответам. */
export interface Mark {
  score: string;
  comment: string;
}
export type Marks = Record<string, Mark>;

/** Правка поля; вернулись к сохранённому — несохранённого больше нет. */
export function editMark(marks: Marks, key: string, saved: Mark, patch: Partial<Mark>): Marks {
  const next = { ...(marks[key] ?? saved), ...patch };
  const { [key]: _, ...rest } = marks;
  return next.score.trim() === saved.score && next.comment.trim() === saved.comment ? rest : { ...rest, [key]: next };
}
