import { useState } from "react";
import type { TestDoc } from "@testor/shared";
import { TopNav, type Section } from "./components/TopNav";
import { newTest } from "./model";
import { Classes } from "./screens/Classes";
import { Connect } from "./screens/Connect";
import { Editor } from "./screens/Editor";
import { Home } from "./screens/Home";

interface EditorState {
  doc: TestDoc;
  path: string | null;
  key: number;
}

export function App() {
  const [section, setSection] = useState<Section>("tests");
  // Редактор теста открывается поверх разделов, на весь экран.
  const [editor, setEditor] = useState<EditorState | null>(null);

  if (editor) {
    return (
      <Editor key={editor.key} initialDoc={editor.doc} initialPath={editor.path} onClose={() => setEditor(null)} />
    );
  }

  return (
    <div className="shell">
      <TopNav current={section} onChange={setSection} />
      <div className="shell-body">
        {section === "tests" && (
          <Home
            onNew={() => setEditor({ doc: newTest(), path: null, key: Date.now() })}
            onOpen={(doc, path) => setEditor({ doc, path, key: Date.now() })}
          />
        )}
        {section === "classes" && <Classes />}
        {section === "connect" && <Connect />}
      </div>
    </div>
  );
}
