import { useEffect, useMemo, useRef, useState } from "react";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import type { DraftInfo, LibraryItem, TestDoc } from "@testor/shared";
import { draftLoad, draftRemove, draftsNew, libraryList, testDelete, testOpen, testsDir, xlsxExport, xlsxImport } from "../api";
import { LoadError } from "../components/LoadError";
import { useDialog } from "../components/Dialog";
import { LaunchWork } from "../components/LaunchWork";
import { PrintView } from "../print/PrintView";
import { Icon } from "../components/Icon";
import { LibraryFilterBar, Level } from "../components/LibraryFilterBar";
import { filterLibrary, recallFilters, rememberFilters, usageText, type LibraryFilters } from "../library";

interface Props {
  onNew: () => void;
  onOpen: (doc: TestDoc, path: string) => void;
  /** Открыть черновик ещё не сохранённого теста. */
  onOpenDraft: (doc: TestDoc, draftKey: string, dirty?: boolean) => void;
  /** Тест раздан — перейти к уроку. */
  onDistributed: () => void;
}

const FILTERS_KEY = "library";

/** Вкладка «Тесты»: библиотека всех тестов с фильтрами. */
export function Home({ onNew, onOpen, onOpenDraft, onDistributed }: Props) {
  const [drafts, setDrafts] = useState<DraftInfo[]>([]);
  const [dialog, ask] = useDialog();
  const [items, setItems] = useState<LibraryItem[] | null>(null);
  const [filters, setFilters] = useState<LibraryFilters>(() => recallFilters(FILTERS_KEY));
  const [folder, setFolder] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [draftsError, setDraftsError] = useState<string | null>(null);
  const [distribute, setDistribute] = useState<{ doc: TestDoc; path: string } | null>(null);
  const [printDoc, setPrintDoc] = useState<TestDoc | null>(null);

  // Большой файл читается секунды: пока он не открыт, окно закрыто от нажатий.
  const [reading, setReading] = useState(false);
  const read = async <T,>(file: Promise<T>): Promise<T> => {
    setReading(true);
    try {
      return await file;
    } finally {
      setReading(false);
    }
  };

  // Старый ответ, пришедший позже нового, вернул бы удалённый тест.
  const asked = useRef(0);
  const load = () => {
    const mine = ++asked.current;
    const fresh = () => mine === asked.current;
    libraryList()
      .then((list) => {
        if (!fresh()) return;
        setItems(list);
        setLoadError(null);
      })
      .catch((e) => fresh() && setLoadError(String(e)));
  };

  const loadDrafts = () =>
    draftsNew()
      .then((list) => {
        setDrafts(list);
        setDraftsError(null);
      })
      .catch((e) => setDraftsError(`черновики: ${e}`));

  useEffect(() => {
    load();
    loadDrafts();
    testsDir().then(setFolder).catch(() => {});
  }, []);

  useEffect(() => rememberFilters(FILTERS_KEY, filters), [filters]);

  const shown = useMemo(() => filterLibrary(items ?? [], filters), [items, filters]);

  const openPath = async (path: string) => {
    try {
      onOpen(await read(testOpen(path)), path);
    } catch (e) {
      setError(`Не удалось открыть «${fileName(path)}»: ${e}`);
      load();
      // Файл испорчен, а несохранённые правки к нему целы: в списке черновиков их нет, раз файл на месте.
      const draft = await draftLoad(path).catch(() => null);
      if (!draft) return;
      const choice = await ask({
        title: "Открыть черновик?",
        text: `Файл «${fileName(path)}» не открывается, но к нему есть черновик с несохранёнными правками.`,
        buttons: [
          { id: "cancel", label: "Отмена" },
          { id: "draft", label: "Открыть черновик", kind: "primary" },
        ],
      });
      if (choice === "draft") onOpenDraft(draft.doc, path);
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

  const removeTest = async (i: LibraryItem) => {
    const ok = await ask({
      title: `Удалить тест «${i.title.trim() || "Без названия"}»?`,
      text: "Файл теста будет удалён с компьютера без возможности восстановления. Проведённые работы останутся в журнале.",
      buttons: [
        { id: "cancel", label: "Отмена" },
        { id: "delete", label: "Удалить", kind: "danger" },
      ],
    });
    if (ok !== "delete") return;
    try {
      await testDelete(i.path);
    } catch (e) {
      setError(String(e));
    }
    load();
    loadDrafts();
  };

  /** «Импорт из Excel»: таблица → новый тест в редакторе (сохранить нужно самому). */
  const importExcel = async () => {
    const path = await openDialog({
      title: "Импорт теста из Excel",
      defaultPath: await testsDir(),
      filters: [{ name: "Таблица Excel", extensions: ["xlsx"] }],
    });
    if (typeof path !== "string") return;
    try {
      const { doc, warnings } = await read(xlsxImport(path));
      if (warnings.length) {
        const ok = await ask({
          title: `Тест прочитан, замечаний: ${warnings.length}`,
          text: <div style={{ whiteSpace: "pre-wrap", maxHeight: "50vh", overflowY: "auto" }}>{warnings.map((w) => `• ${w}`).join("\n")}</div>,
          buttons: [
            { id: "cancel", label: "Отмена" },
            { id: "open", label: "Открыть в редакторе", kind: "primary" },
          ],
        });
        if (ok !== "open") return;
      }
      onOpenDraft(doc, `new:${crypto.randomUUID()}`, true);
    } catch (e) {
      setError(String(e));
    }
  };

  const exportExcel = async (i: LibraryItem) => {
    try {
      const doc = await read(testOpen(i.path));
      const name = doc.title.trim().replace(/[\\/:*?"<>|]/g, "_") || "Тест";
      const chosen = await saveDialog({
        title: "Экспорт в Excel",
        defaultPath: `${folder || (await testsDir())}/${name}.xlsx`,
        filters: [{ name: "Таблица Excel", extensions: ["xlsx"] }],
      });
      if (!chosen) return;
      await xlsxExport(doc, chosen.toLowerCase().endsWith(".xlsx") ? chosen : `${chosen}.xlsx`);
    } catch (e) {
      setError(String(e));
    }
  };

  const startDistribute = async (path: string) => {
    try {
      setDistribute({ doc: await read(testOpen(path)), path });
    } catch (e) {
      setError(`Не удалось открыть «${fileName(path)}»: ${e}`);
      load();
    }
  };

  return (
    <div className="page">
      <div className="page-head">
        <div className="title-block">
          <div className="kicker">Библиотека</div>
          <h1 className="page-title">Тесты</h1>
        </div>
        <div className="page-actions">
          <button className="btn btn-secondary btn-tall" onClick={importExcel} title="Создать тест из таблицы Excel">
            Импорт из Excel…
          </button>
          <button className="btn btn-secondary btn-tall" onClick={pickFile}>
            Открыть файл…
          </button>
          <button className="btn btn-primary btn-tall" onClick={onNew}>
            <Icon name="plus" /> Новый тест
          </button>
        </div>
      </div>

      <LoadError error={loadError} onRetry={load} stale={items !== null} />
      <LoadError error={draftsError} onRetry={loadDrafts} stale={drafts.length > 0} />
      {error && (
        <div className="alert" onClick={() => setError(null)}>
          {error}
        </div>
      )}

      {drafts.length > 0 && (
        <div className="drafts">
          <div className="kicker">Черновики</div>
          {drafts.map((d) => (
            <div key={d.key} className="draft-row">
              <button
                className="link"
                onClick={async () => {
                  try {
                    const draft = await draftLoad(d.key);
                    if (draft) return onOpenDraft(draft.doc, d.key);
                    setError(`Черновик «${d.title.trim() || "Без названия"}» не читается.`);
                  } catch (e) {
                    setError(`Не удалось открыть черновик: ${e}`);
                  }
                  loadDrafts();
                }}
              >
                {d.title.trim() || "Без названия"}
              </button>
              <span className="small muted">черновик от {new Date(d.savedAt).toLocaleString("ru-RU", { day: "numeric", month: "long", hour: "2-digit", minute: "2-digit" })}</span>
              <button
                className="btn btn-icon"
                title="Удалить черновик"
                onClick={async () => {
                  const ok = await ask({
                    title: `Удалить черновик «${d.title.trim() || "Без названия"}»?`,
                    text: "Несохранённая работа пропадёт, вернуть её будет нельзя.",
                    buttons: [
                      { id: "cancel", label: "Отмена" },
                      { id: "delete", label: "Удалить", kind: "danger" },
                    ],
                  });
                  if (ok !== "delete") return;
                  await draftRemove(d.key).catch((e) => setError(`Не удалось удалить черновик: ${e}`));
                  loadDrafts();
                }}
              >
                <Icon name="x" />
              </button>
            </div>
          ))}
        </div>
      )}

      {items && items.length > 0 && <LibraryFilterBar items={items} filters={filters} onChange={setFilters} />}

      {items === null ? null : items.length === 0 ? (
        <p className="empty-note">
          Здесь появятся ваши тесты. Они хранятся в папке <span className="italic">{folder}</span> — туда же можно
          положить тесты, полученные от коллег.
        </p>
      ) : (
        <div className="lib-table">
          <div className="lib-row lib-head">
            <span>Тест</span>
            <span>Предмет</span>
            <span>Класс</span>
            <span>Уровень</span>
            <span>Вопр.</span>
            <span>Проводился</span>
            <span />
          </div>
          {shown.map((i) => (
            <div key={i.path} className="lib-row" onClick={() => openPath(i.path)} title={i.path}>
              <span className="lib-title">{i.title.trim() || "Без названия"}</span>
              <span>{i.subject}</span>
              <span className="num">{i.gradeLevel}</span>
              <Level difficulty={i.difficulty} />
              <span className="num">{i.questionCount}{i.variantCount > 1 && <span className="variant-chip" title="Вариантов теста">×{i.variantCount}</span>}</span>
              <span className={i.usage.count ? "lib-usage" : "lib-usage new"}>{usageText(i)}</span>
              <span className="lib-actions">
                <button
                  className="btn btn-ghost"
                  onClick={(e) => {
                    e.stopPropagation();
                    exportExcel(i);
                  }}
                  title="Весь тест в один файл Excel"
                >
                  Excel
                </button>
                <button
                  className="btn btn-ghost danger"
                  onClick={(e) => {
                    e.stopPropagation();
                    removeTest(i);
                  }}
                  title="Удалить тест с компьютера"
                >
                  Удалить
                </button>
              <button
                className="btn btn-primary"
                onClick={(e) => {
                  e.stopPropagation();
                  startDistribute(i.path);
                }}
                title="Раздать тест ученикам по QR-коду"
              >
                Раздать
              </button>
              <button
                className="btn btn-ghost"
                onClick={async (e) => {
                  e.stopPropagation();
                  try {
                    setPrintDoc(await testOpen(i.path));
                  } catch (err) {
                    setError(`Не удалось открыть «${fileName(i.path)}»: ${err}`);
                  }
                }}
                title="Печать теста и ключа ответов"
              >
                Печать…
              </button>
              </span>
            </div>
          ))}
          {shown.length === 0 && <p className="empty-note">Под выбранные фильтры тестов нет.</p>}
        </div>
      )}
      {items && items.length > 0 && (
        <div className="small muted">
          {shown.length === items.length ? `Тестов: ${items.length}` : `Показано ${shown.length} из ${items.length}`} · папка{" "}
          <span className="italic">{folder}</span>
        </div>
      )}
      {dialog}
      {reading && (
        <div className="reading" role="status">
          Читаю файл…
        </div>
      )}
      {printDoc && <PrintView doc={printDoc} onClose={() => setPrintDoc(null)} />}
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
