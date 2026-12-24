// Копии журнала: список и возврат к одной из них. Нужен и в журнале, и на экране сбоя.
import { useEffect, useState } from "react";
import { backupRestore, backupsList, type JournalCopy, type StartupProblem } from "../api";
import { CLASSES, count, LESSONS } from "../text";

const when = (made: string) => {
  const d = new Date(made);
  return `${d.toLocaleDateString("ru-RU", { day: "numeric", month: "long", year: "numeric" })}, ${d.toLocaleTimeString("ru-RU", { hour: "2-digit", minute: "2-digit" })}`;
};
const size = (bytes: number) => (bytes < 1_000_000 ? "меньше 1 МБ" : `${Math.round(bytes / 1_000_000)} МБ`);

export function Backups({ damaged = false, onDone }: { damaged?: boolean; onDone: (next: StartupProblem | null) => void }) {
  const [copies, setCopies] = useState<JournalCopy[] | null>(null);
  const [chosen, setChosen] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    backupsList().then(setCopies).catch((e) => setError(String(e)));
  }, []);

  const restore = async (name: string) => {
    setBusy(true);
    setError(null);
    try {
      onDone(await backupRestore(name));
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="backups">
      {error && <p className="error-text" role="alert">{error}</p>}
      {copies?.length === 0 && <p className="muted">Копий пока нет.</p>}
      {copies?.map((c) => (
        <div key={c.name} className="backup-row">
          <div>
            <b>{when(c.made)}</b>
            <div className="small muted">
              {count(c.classes, CLASSES)}, {count(c.lessons, LESSONS)} · {size(c.size)}
              {c.beforeUpdate && " · перед обновлением программы"}
              {c.beforeRestore && " · перед прошлым восстановлением"}
            </div>
          </div>
          {chosen !== c.name ? (
            <button className="btn btn-secondary" disabled={busy} onClick={() => setChosen(c.name)}>
              Восстановить…
            </button>
          ) : (
            <div className="backup-confirm">
              <p className="small">
                {damaged
                  ? "Всё, что было после этой копии, останется только в повреждённом файле."
                  : "Журнал станет таким, каким был в этот момент: классы, уроки, оценки. Нынешнее состояние сохранится отдельной копией в этом списке."}
              </p>
              <button className="btn btn-primary" disabled={busy} onClick={() => restore(c.name)}>
                {busy ? "Восстанавливаю…" : "Восстановить"}
              </button>
              <button className="btn btn-secondary" disabled={busy} onClick={() => setChosen(null)}>
                Отмена
              </button>
            </div>
          )}
        </div>
      ))}
    </div>
  );
}
