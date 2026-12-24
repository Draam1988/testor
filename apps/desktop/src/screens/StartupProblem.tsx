// Экран вместо программы, когда журнал не открылся: объяснить и дать выход, а не закрыться молча.
import { useEffect, useState, type ReactNode } from "react";
import { openDataFolder, startupNewJournal, startupProblem, startupRetry, type StartupProblem } from "../api";

const TEXT: Record<StartupProblem["kind"], { title: string; lead: string }> = {
  damaged: {
    title: "Журнал повреждён",
    lead: "Файл с классами, уроками и оценками не читается. Тесты хранятся отдельно и не пострадали. Копии журнала программа складывает в папку backups. Чтобы вернуться к копии: закройте программу, уберите из папки файлы journal.db, journal.db-wal и journal.db-shm, затем положите копию под именем journal.db.",
  },
  newer: {
    title: "Нужна более новая программа",
    lead: "Журнал создан более новой версией Тестора. С ним всё в порядке — установите свежую версию программы.",
  },
  other: {
    title: "Программа не смогла начать работу",
    lead: "Проверьте, что на диске есть свободное место и папка программы доступна для записи, и попробуйте ещё раз.",
  },
};

export function StartupGate({ children }: { children: ReactNode }) {
  // undefined — ещё не знаем: до ответа программы разделы открывать нельзя.
  const [problem, setProblem] = useState<StartupProblem | null | undefined>(undefined);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [confirm, setConfirm] = useState(false);

  const run = async (action: () => Promise<StartupProblem | null>) => {
    setBusy(true);
    setError(null);
    try {
      const next = await action();
      setProblem(next);
      if (next) setError("Не получилось: причина та же или новая — она указана выше.");
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
      setConfirm(false);
    }
  };

  useEffect(() => {
    startupProblem()
      .then(setProblem)
      .catch((e) => setProblem({ kind: "other", message: String(e), folder: "" }));
  }, []);

  if (problem === undefined) return null;
  if (problem === null) return <>{children}</>;
  const text = TEXT[problem.kind];
  return (
    <div className="page startup-problem" role="alert">
      <h1>{text.title}</h1>
      <p>{text.lead}</p>
      <p className="small muted">{problem.message}</p>
      {problem.folder && <p className="small muted">Папка: {problem.folder}</p>}
      {error && <p className="error-text">{error}</p>}
      <div className="startup-actions">
        <button className="btn btn-primary" disabled={busy} onClick={() => run(startupRetry)}>
          Попробовать ещё раз
        </button>
        <button className="btn btn-secondary" onClick={() => openDataFolder().catch((e) => setError(String(e)))}>
          Открыть папку
        </button>
        {problem.kind === "damaged" && !confirm && (
          <button className="btn btn-secondary" disabled={busy} onClick={() => setConfirm(true)}>
            Начать новый журнал…
          </button>
        )}
      </div>
      {confirm && (
        <div className="startup-confirm">
          <p>Программа откроется с пустым журналом: без классов, уроков и оценок. Повреждённый файл останется в папке под другим именем.</p>
          <div className="startup-actions">
            <button className="btn btn-primary" disabled={busy} onClick={() => run(startupNewJournal)}>
              Начать новый журнал
            </button>
            <button className="btn btn-secondary" onClick={() => setConfirm(false)}>
              Отмена
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
