import { useEffect, useState } from "react";
import type { TestDoc } from "@testor/shared";
import { TopNav, type Section } from "./components/TopNav";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { lessonView } from "./api";
import { newTest } from "./model";
import { Classes } from "./screens/Classes";
import { Connect } from "./screens/Connect";
import { Editor } from "./screens/Editor";
import { Home } from "./screens/Home";
import { Lesson } from "./screens/Lesson";

interface EditorState {
  doc: TestDoc;
  path: string | null;
  key: number;
}

export function App() {
  const [section, setSection] = useState<Section>("tests");
  // Редактор теста открывается поверх разделов, на весь экран.
  const [editor, setEditor] = useState<EditorState | null>(null);

  // Если урок уже идёт (программу перезапустили посреди урока) — сразу открываем его.
  useEffect(() => {
    lessonView()
      .then((v) => v && setSection("lesson"))
      .catch(() => {});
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
        onClose={() => setEditor(null)}
        onDistributed={() => {
          setEditor(null);
          setSection("lesson");
        }}
      />
    );
  }

  return (
    <div className="shell">
      <TopNav current={section} onChange={setSection} />
      <div className="shell-body">
        {section === "lesson" && <Lesson onGoToClasses={() => setSection("classes")} />}
        {section === "tests" && (
          <Home
            onNew={() => setEditor({ doc: newTest(), path: null, key: Date.now() })}
            onOpen={(doc, path) => setEditor({ doc, path, key: Date.now() })}
            onDistributed={() => setSection("lesson")}
          />
        )}
        {section === "classes" && <Classes />}
        {section === "connect" && <Connect />}
      </div>
    </div>
  );
}
