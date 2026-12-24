/** Ответы, не успевшие до конца работы, — чтобы ученик не думал, что они засчитаны. */
export function LateNote({ late, waiting, title }: { late: number; waiting: number; title?: string }) {
  const text = waiting
    ? `Не ушли до конца работы ответы: ${waiting}. Отправляем их учителю, не закрывайте страницу.`
    : late
      ? `${title ?? ""}Пришли после конца работы ответы: ${late}. Сами они в балл не входят — решает учитель.`
      : null;
  return text && <p class="note small center-text" role="status">{text}</p>;
}
