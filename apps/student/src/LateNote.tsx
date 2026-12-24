/** Ответы, не успевшие до конца работы, — чтобы ученик не думал, что они засчитаны. */
export function LateNote({ late, waiting }: { late: number; waiting: number }) {
  if (waiting) return <p class="note small center-text">Не ушли до конца работы ответы: {waiting}. Отправляем их учителю, не закрывайте страницу.</p>;
  if (!late) return null;
  return <p class="note small center-text">Пришли после конца работы ответы: {late}. Они не засчитаны — учитель видит их и может засчитать.</p>;
}
