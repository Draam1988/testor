import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import type { RecentTest, TestDoc } from "@testor/shared";
import { recentList, recentRemove, testOpen, testsDir } from "../api";

interface Props {
  onNew: () => void;
  onOpen: (doc: TestDoc, path: string) => void;
}

export function Home({ onNew, onOpen }: Props) {
  const [recent, setRecent] = useState<RecentTest[]>([]);
  const [error, setError] = useState<string | null>(null);

  const loadRecent = () => recentList().then(setRecent).catch((e) => setError(String(e)));

  useEffect(() => {
    loadRecent();
    getCurrentWindow().setTitle("Тестор").catch(() => {});
  }, []);

  const openPath = async (path: string) => {
    try {
      onOpen(await testOpen(path), path);
    } catch (e) {
      setError(`Не удалось открыть «${fileName(path)}»: ${e}`);
      loadRecent();
    }
  };

  const pickFile = async () => {
    const path = await openDialog({
      title: "Открыть тест",
      defaultPath: await testsDir(),
      filters: [{ name: "Тест", extensions: ["test"] }],
    });
    if (typeof path === "string") openPath(path);
  };

  const forget = async (path: string) => {
    await recentRemove(path);
    loadRecent();
  };

  return (
    <div className="app home">

      {error && (
        <div className="alert" onClick={() => setError(null)}>
          {error}
        </div>
      )}

      <div className="home-actions">
        <button className="primary big" onClick={onNew}>
          + Новый тест
        </button>
        <button className="big" onClick={pickFile}>
          Открыть…
        </button>
      </div>

      <section>
        <h2>Недавние тесты</h2>
        {recent.length === 0 ? (
          <p className="muted">Здесь появятся тесты, которые вы создадите или откроете.</p>
        ) : (
          <ul className="recent">
            {recent.map((r) => (
              <li key={r.path} className={r.exists ? "" : "missing"}>
                <button className="recent-open" disabled={!r.exists} onClick={() => openPath(r.path)}>
                  <span className="recent-title">{r.title.trim() || fileName(r.path)}</span>
                  <span className="muted recent-path">{r.exists ? r.path : "Файл не найден — перемещён или удалён"}</span>
                </button>
                <span className="muted recent-date">{new Date(r.openedAt).toLocaleDateString()}</span>
                <button className="icon-btn" title="Убрать из списка (файл не удаляется)" onClick={() => forget(r.path)}>
                  ✕
                </button>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}

const fileName = (path: string) => path.split(/[\\/]/).pop() ?? path;
