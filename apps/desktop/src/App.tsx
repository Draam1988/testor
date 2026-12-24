import { useCallback, useEffect, useRef, useState } from "react";
import type { TestDoc } from "@testor/shared";
import { TopNav, type LiveLesson, type Section } from "./components/TopNav";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { listen } from "@tauri-apps/api/event";
import { lessonLive, takeOpenedFiles, testOpen } from "./api";
import { useDialog } from "./components/Dialog";
import { newTest } from "./model";
import { hasUnsaved, useHasUnsaved } from "./unsaved";
import { Classes } from "./screens/Classes";
import { Connect } from "./screens/Connect";
import { Editor } from "./screens/Editor";
import { History } from "./screens/History";
import { Home } from "./screens/Home";
import { Lesson } from "./screens/Lesson";
import { RoomCodes } from "./screens/RoomCodes";

interface EditorState {
  doc: TestDoc;
  path: string | null;
  key: number;
  /** Ключ черновика ещё не сохранённого теста ("new:…"). */
  draftKey?: string;
  /** Тест ещё нигде не сохранён (импорт из Excel) — закрытие спросит, сохранять ли. */
  dirty?: boolean;
}

const fileName = (path: string) => path.split(/[\\/]/).pop() ?? path;

export function App() {
  const [section, setSection] = useState<Section>("tests");
  // Редактор теста открывается поверх разделов, на весь экран.
  const [editor, setEditor] = useState<EditorState | null>(null);

  // Идущий урок — для индикатора в шапке. Если урок уже идёт (программу перезапустили
  // посреди урока) — сразу открываем его.
  const [live, setLive] = useState<LiveLesson | null>(null);
  // Ответы приходят не по порядку: показывается только ответ на последний вопрос.
  const asked = useRef(0);
  const loadLive = () => {
    const mine = ++asked.current;
    lessonLive()
      .then((lesson) => mine === asked.current && setLive(lesson && { className: lesson.className, startedAt: lesson.startedAt }))
      .catch(() => {});
  };
  // Урок могли начать или завершить на текущей вкладке — перечитываем при переходе.
  useEffect(() => {
    loadLive();
  }, [section, editor]);
  useEffect(() => {
    const load = loadLive;
    lessonLive()
      .then((lesson) => lesson && setSection("lesson"))
      .catch(() => {});
    load();
    const unlisten = listen("lesson-changed", load);
    const timer = setInterval(load, 5000);
    return () => {
      clearInterval(timer);
      unlisten.then((f) => f());
    };
  }, []);

  const [openError, setOpenError] = useState<string | null>(null);
  // Файл, который открыли, пока занят редактор: ждёт его закрытия.
  const [waiting, showWaiting] = useState<string | null>(null);
  // Читается и из окна «Сохранить?», которое открыли до того, как пришёл файл.
  const waitingRef = useRef<string | null>(null);
  const setWaiting = (path: string | null) => {
    waitingRef.current = path;
    showWaiting(path);
  };
  const editorPath = useRef<string | null>(null);
  const keepEditorPath = useCallback((path: string) => {
    editorPath.current = path;
  }, []);
  const editorOpen = useRef(false);
  editorOpen.current = editor !== null;
  useEffect(() => {
    editorPath.current = editor?.path ?? null;
  }, [editor]);

  // Закрытие программы с введённым, но не сохранённым баллом. В редакторе — свой вопрос.
  const unsaved = useHasUnsaved();
  const [dialog, ask] = useDialog();
  useEffect(() => {
    if (!unsaved) return;
    const win = getCurrentWindow();
    const unlisten = win.onCloseRequested(async (e) => {
      e.preventDefault();
      const choice = await ask({
        title: "Закрыть программу?",
        text: "Балл или комментарий введён, но не сохранён.",
        buttons: [
          { id: "discard", label: "Закрыть без сохранения", kind: "danger" },
          { id: "back", label: "Вернуться", kind: "primary" },
        ],
      });
      if (choice === "discard") await win.destroy();
    });
    return () => {
      unlisten.then((f) => f());
    };
  }, [unsaved, ask]);

  const openFile = async (path: string) => {
    setWaiting(null);
    try {
      const doc = await testOpen(path);
      // Второй щелчок по тому же файлу: первый его уже открыл.
      if (path === editorPath.current) return;
      // Пока файл читался, могли открыть другой тест — его не закрываем.
      if (editorOpen.current || hasUnsaved()) return setWaiting(path);
      setEditor({ doc, path, key: Date.now() });
    } catch (e) {
      setOpenError(`Не удалось открыть файл: ${e}`);
    }
  };

  /** Библиотека дочитала файл. За это время могли открыть другой тест — его не заменяем. */
  const openRead = (next: Omit<EditorState, "key">) => {
    if (!editorOpen.current) return setEditor({ ...next, key: Date.now() });
    if (next.path && next.path !== editorPath.current) setWaiting(next.path);
  };

  // Файлы .test, открытые двойным щелчком (при запуске или в уже запущенной программе).
  useEffect(() => {
    const openPending = async () => {
      const files = await takeOpenedFiles().catch(() => [] as string[]);
      const path = files[files.length - 1];
      // Этот тест уже открыт в редакторе.
      if (!path || path === editorPath.current) return;
      if (editorOpen.current || hasUnsaved()) {
        setWaiting(path);
        return;
      }
      openFile(path);
    };
    openPending();
    const unlisten = listen("open-files", openPending);
    return () => {
      unlisten.then((f) => f());
    };
  }, []);

  // Редактор пишет в заголовок окна название теста — после выхода возвращаем обычный.
  useEffect(() => {
    if (!editor) getCurrentWindow().setTitle("Тестор").catch(() => {});
  }, [editor]);

  if (editor) {
    return (
      <Editor
        key={editor.key}
        initialDoc={editor.doc}
        initialPath={editor.path}
        initialDraftKey={editor.draftKey}
        initialDirty={editor.dirty}
        waitingFile={waiting && fileName(waiting)}
        onPath={keepEditorPath}
        onClose={() => {
          setEditor(null);
          editorOpen.current = false;
          editorPath.current = null;
          if (waitingRef.current) openFile(waitingRef.current);
        }}
        onDistributed={() => {
          setEditor(null);
          setSection("lesson");
        }}
      />
    );
  }

  return (
    <div className="shell">
      <TopNav current={section} onChange={setSection} live={live} />
      {openError && (
        <div className="alert app-alert" onClick={() => setOpenError(null)}>
          {openError}
        </div>
      )}
      {waiting && (
        <div className="alert app-alert">
          Ждёт файл «{fileName(waiting)}».{" "}
          <button className="link" onClick={() => openFile(waiting)}>
            Открыть
          </button>
        </div>
      )}
      <div className="shell-body">
        {section === "lesson" && <Lesson onGoToClasses={() => setSection("classes")} onGoToCodes={() => setSection("codes")} />}
        {section === "tests" && (
          <Home
            onNew={() => setEditor({ doc: newTest(), path: null, key: Date.now() })}
            onOpen={(doc, path) => openRead({ doc, path })}
            onOpenDraft={(doc, draftKey, dirty) => openRead({ doc, path: null, draftKey, dirty })}
            onDistributed={() => setSection("lesson")}
          />
        )}
        {section === "classes" && <Classes />}
        {section === "codes" && <RoomCodes />}
        {section === "history" && <History />}
        {section === "connect" && <Connect />}
      </div>
      {dialog}
    </div>
  );
}
