import { useEffect, useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import type { RecentTest, TestDoc } from "@testor/shared";
import { recentList, recentRemove, testOpen, testsDir } from "../api";
import { LaunchWork } from "../components/LaunchWork";

interface Props {
  onNew: () => void;
  onOpen: (doc: TestDoc, path: string) => void;
  /** Тест раздан — перейти к уроку. */
  onDistributed: () => void;
}

export function Home({ onNew, onOpen, onDistributed }: Props) {
  const [recent, setRecent] = useState<RecentTest[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [distribute, setDistribute] = useState<{ doc: TestDoc; path: string } | null>(null);

  const loadRecent = () => recentList().then(setRecent).catch((e) => setError(String(e)));

  useEffect(() => {
    loadRecent();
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

  const startDistribute = async (path: string) => {
    try {
      setDistribute({ doc: await testOpen(path), path });
    } catch (e) {
      setError(`Не удалось открыть «${fileName(path)}»: ${e}`);
      loadRecent();
    }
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
                {r.exists && (
                  <button className="distribute-btn" onClick={() => startDistribute(r.path)} title="Раздать тест ученикам по QR-коду">
                    Раздать
                  </button>
                )}
                <button className="icon-btn" title="Убрать из списка (файл не удаляется)" onClick={() => forget(r.path)}>
                  ✕
                </button>
              </li>
            ))}
          </ul>
        )}
      </section>
      {distribute && (
        <LaunchWork
          doc={distribute.doc}
          path={distribute.path}
          onClose={() => setDistribute(null)}
          onLaunched={() => {
            setDistribute(null);
            onDistributed();
          }}
        />
      )}
    </div>
  );
}

const fileName = (path: string) => path.split(/[\\/]/).pop() ?? path;
