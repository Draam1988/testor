import { useEffect, useMemo, useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import type { LibraryItem, TestDoc } from "@testor/shared";
import { libraryList, testOpen, testsDir } from "../api";
import { LaunchWork } from "../components/LaunchWork";
import { LibraryFilterBar, TestTags } from "../components/LibraryFilterBar";
import { filterLibrary, recallFilters, rememberFilters, usageText, type LibraryFilters } from "../library";

interface Props {
  onNew: () => void;
  onOpen: (doc: TestDoc, path: string) => void;
  /** Тест раздан — перейти к уроку. */
  onDistributed: () => void;
}

const FILTERS_KEY = "library";

/** Вкладка «Тесты»: библиотека всех тестов с фильтрами. */
export function Home({ onNew, onOpen, onDistributed }: Props) {
  const [items, setItems] = useState<LibraryItem[] | null>(null);
  const [filters, setFilters] = useState<LibraryFilters>(() => recallFilters(FILTERS_KEY));
  const [folder, setFolder] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [distribute, setDistribute] = useState<{ doc: TestDoc; path: string } | null>(null);

  const load = () =>
    libraryList()
      .then(setItems)
      .catch((e) => setError(String(e)));

  useEffect(() => {
    load();
    testsDir().then(setFolder).catch(() => {});
  }, []);

  useEffect(() => rememberFilters(FILTERS_KEY, filters), [filters]);

  const shown = useMemo(() => filterLibrary(items ?? [], filters), [items, filters]);

  const openPath = async (path: string) => {
    try {
      onOpen(await testOpen(path), path);
    } catch (e) {
      setError(`Не удалось открыть «${fileName(path)}»: ${e}`);
      load();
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
      load();
    }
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

      {items && items.length > 0 && <LibraryFilterBar items={items} filters={filters} onChange={setFilters} />}

      <section>
        {items === null ? null : items.length === 0 ? (
          <p className="muted">
            Здесь появятся ваши тесты. Они хранятся в папке <code>{folder}</code> — туда же можно положить тесты,
            полученные от коллег.
          </p>
        ) : shown.length === 0 ? (
          <p className="muted">Под выбранные фильтры тестов нет.</p>
        ) : (
          <ul className="library">
            {shown.map((i) => (
              <li key={i.path}>
                <button className="lib-open" onClick={() => openPath(i.path)} title={i.path}>
                  <span className="lib-title">{i.title.trim() || "Без названия"}</span>
                  <span className="lib-meta">
                    <TestTags item={i} />
                    <span className="muted small">
                      {i.questionCount} вопр. · <span className={i.usage.count ? "" : "new-mark"}>{usageText(i)}</span>
                    </span>
                  </span>
                </button>
                <button className="distribute-btn" onClick={() => startDistribute(i.path)} title="Раздать тест ученикам по QR-коду">
                  Раздать
                </button>
              </li>
            ))}
          </ul>
        )}
        {items && items.length > 0 && (
          <p className="muted small lib-foot">
            {shown.length === items.length ? `Тестов: ${items.length}` : `Показано ${shown.length} из ${items.length}`} · папка{" "}
            <code>{folder}</code>
          </p>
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
