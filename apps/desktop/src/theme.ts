// Тема окна учителя: светлая (по умолчанию) или тёмная. Выбор запоминается.
import { getCurrentWindow } from "@tauri-apps/api/window";

export type Theme = "light" | "dark";
const KEY = "testor.theme";

export function loadTheme(): Theme {
  try {
    return localStorage.getItem(KEY) === "dark" ? "dark" : "light";
  } catch {
    return "light";
  }
}

/** Применить тему: стили страницы и заголовок окна (macOS/Windows). */
export function applyTheme(theme: Theme) {
  document.documentElement.dataset.theme = theme;
  document.documentElement.style.colorScheme = theme;
  try {
    localStorage.setItem(KEY, theme);
  } catch {
    /* не страшно — после перезапуска будет светлая */
  }
  if ("__TAURI_INTERNALS__" in window) getCurrentWindow().setTheme(theme).catch(() => {});
}
