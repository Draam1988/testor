import React from "react";
import ReactDOM from "react-dom/client";
import { App } from "./App";
import { StartupGate } from "./screens/StartupProblem";
import "./style.css";
import { applyTheme, loadTheme } from "./theme";

// Тема — до первой отрисовки, чтобы окно не мигало светлым.
applyTheme(loadTheme());

const render = () =>
  ReactDOM.createRoot(document.getElementById("root")!).render(
    <React.StrictMode>
      <StartupGate>
        <App />
      </StartupGate>
    </React.StrictMode>,
  );

// В обычном браузере (без Tauri) в режиме разработки подключаем заглушку команд.
if (import.meta.env.DEV && !("__TAURI_INTERNALS__" in window)) {
  import("./devMock").then(render);
} else {
  render();
}
