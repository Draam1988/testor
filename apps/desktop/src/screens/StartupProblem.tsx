// Экран вместо программы, когда журнал не открылся: объяснить и дать выход, а не закрыться молча.
import { useEffect, useState, type ReactNode } from "react";
import { Backups } from "../components/Backups";
import { openDataFolder, startupNewJournal, startupProblem, startupRetry, type StartupProblem } from "../api";

const TEXT: Record<StartupProblem["kind"], { title: string; lead: string }> = {
  damaged: {
    title: "Журнал повреждён",
    lead: "Файл с классами, уроками и оценками не читается. Тесты хранятся отдельно и не пострадали. Если ниже есть копия, журнал можно вернуть из неё.",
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

  const done = (next: StartupProblem | null) => {
    setProblem(next);
    setError(next && "Не получилось: причина та же или новая — она указана выше.");
  };

  const run = async (action: () => Promise<StartupProblem | null>) => {
    setBusy(true);
    setError(null);
    try {
      done(await action());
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
      {problem.kind === "damaged" && <Backups damaged disabled={busy} onBusy={setBusy} onDone={done} />}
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
          <p>Программа откроется с пустым журналом: без классов, уроков и оценок. Повреждённый файл останется в папке под другим именем, копии прежнего журнала — в списке «Копии…».</p>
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
