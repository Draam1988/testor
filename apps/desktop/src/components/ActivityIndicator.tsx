import type { ActivitySummary } from "@testor/shared";

export function ActivityIndicator({ activity, offline = false }: { activity?: ActivitySummary; offline?: boolean }) {
  if (!activity || (!activity.count && !activity.hidden)) return null;
  const seconds = Math.floor(activity.hiddenMs / 1000);
  const duration = seconds >= 60 ? `${Math.floor(seconds / 60)} мин ${seconds % 60} с` : `${seconds} с`;
  return <span className={`activity-indicator${activity.hidden ? " warn-text" : " muted"}`} title="События переданы телефоном. Скрытие страницы или блокировка экрана сами по себе не доказывают списывание. При обрыве связи сведения могут прийти позже.">
    {activity.hidden ? (offline ? "Последнее событие: страница скрыта · " : "Страница скрыта · ") : "Скрытия страницы: "}
    {activity.count} · {duration}
  </span>;
}
