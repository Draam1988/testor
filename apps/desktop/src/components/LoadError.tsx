/** Данные не загрузились: причина и «Повторить» вместо пустого экрана или «ничего нет». */
export function LoadError({ error, onRetry, stale }: { error: string | null; onRetry: () => void; /** Прежние данные остались на экране. */ stale?: boolean }) {
  if (!error) return null;
  return (
    <div className="alert" role="alert">
      {stale ? "Не удалось обновить данные, на экране — прежние" : "Не удалось загрузить данные"}: {error}{" "}
      <button className="link" onClick={onRetry}>
        Повторить
      </button>
    </div>
  );
}
