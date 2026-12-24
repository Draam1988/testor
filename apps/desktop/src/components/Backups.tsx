// Копии журнала: список и возврат к одной из них. Нужен и в журнале, и на экране сбоя.
import { LoadError } from "./LoadError";
import { useEffect, useState } from "react";
import { backupRestore, backupsList, type JournalCopies, type JournalCopy, type StartupProblem } from "../api";
import { CLASSES, count, LESSONS } from "../text";

const when = (made: string) => {
  const d = new Date(made);
  return `${d.toLocaleDateString("ru-RU", { day: "numeric", month: "long", year: "numeric" })}, ${d.toLocaleTimeString("ru-RU", { hour: "2-digit", minute: "2-digit" })}`;
};
const KIND: Record<JournalCopy["kind"], string> = {
  daily: "",
  before_update: " · перед обновлением программы",
  before_restore: " · перед прошлым восстановлением",
  before_delete: " · перед удалением из журнала",
  old_journal: " · из прежнего журнала",
};
const size = (bytes: number) => (bytes < 1_000_000 ? "меньше 1 МБ" : `${Math.round(bytes / 1_000_000)} МБ`);

interface Props {
  damaged?: boolean;
  /** Окно снаружи занято другим действием. */
  disabled?: boolean;
  /** Пока идёт восстановление, окно вокруг закрывать нельзя. */
  onBusy: (busy: boolean) => void;
  onDone: (next: StartupProblem | null) => void;
}

export function Backups({ damaged = false, disabled = false, onBusy, onDone }: Props) {
  const [copies, setCopies] = useState<JournalCopies | null>(null);
  const [chosen, setChosen] = useState<string | null>(null);
  const [restoring, setRestoring] = useState(false);
  const busy = restoring || disabled;
  const [error, setError] = useState<string | null>(null);

  const [loadError, setLoadError] = useState<string | null>(null);
  const load = () => {
    setLoadError(null);
    backupsList().then(setCopies).catch((e) => setLoadError(String(e)));
  };
  useEffect(load, []);

  const restore = async (name: string) => {
    setRestoring(true);
    onBusy(true);
    setError(null);
    try {
      onDone(await backupRestore(name));
    } catch (e) {
      setError(String(e));
    } finally {
      setRestoring(false);
      onBusy(false);
    }
  };

  return (
    <>
      {copies?.failure && <p className="error-text">Последняя копия не удалась: {copies.failure}</p>}
      {copies?.list.length === 0 && (
        <p className="muted">
          {copies.unreadable
            ? "Копий, которые открываются, нет."
            : damaged
              ? "Копий нет. Откройте папку и сохраните повреждённый файл, потом начните новый журнал."
              : "Копий пока нет."}
        </p>
      )}
      <div className="backups">
      {copies?.list.map((c) => (
        <div key={c.name} className="backup-row">
          <div>
            <b>{when(c.made)}</b>
            <div className="small muted">
              {count(c.classes, CLASSES)}, {count(c.lessons, LESSONS)} · {size(c.size)}
              {KIND[c.kind]}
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
              <button className="btn btn-primary" autoFocus disabled={busy} onClick={() => restore(c.name)}>
                {restoring ? "Восстанавливаю…" : "Восстановить"}
              </button>
              <button className="btn btn-secondary" disabled={busy} onClick={() => setChosen(null)}>
                Отмена
              </button>
            </div>
          )}
        </div>
      ))}
      </div>
      {!!copies?.unreadable && <p className="small muted">Не открываются: {copies.unreadable} — повреждены или созданы более новой программой.</p>}
      <LoadError error={loadError} onRetry={load} />
      {error && <p className="error-text" role="alert">{error}</p>}
    </>
  );
}
