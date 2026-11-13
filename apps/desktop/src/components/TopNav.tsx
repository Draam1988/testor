import { useState } from "react";
import { applyTheme, loadTheme, type Theme } from "../theme";
import { Icon } from "./Icon";

export type Section = "lesson" | "tests" | "classes" | "codes" | "history" | "connect";

const SECTIONS: [Section, string][] = [
  ["lesson", "Урок"],
  ["tests", "Тесты"],
  ["classes", "Классы"],
  ["codes", "Коды кабинетов"],
  ["history", "Журнал"],
  ["connect", "Проверка связи"],
];

/** Идущий урок — индикатор в шапке на всех вкладках. */
export interface LiveLesson {
  className: string | null;
  startedAt: number;
}

/** Верхняя навигация по разделам программы. */
export function TopNav({
  current,
  onChange,
  live,
}: {
  current: Section;
  onChange: (s: Section) => void;
  live: LiveLesson | null;
}) {
  const time = live && new Date(live.startedAt).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  return (
    <header className="topnav">
      <div className="brand">Тестор</div>
      <nav>
        {SECTIONS.map(([id, label]) => (
          <button key={id} className={id === current ? "on" : ""} onClick={() => onChange(id)}>
            {label}
          </button>
        ))}
      </nav>
      <div className="right">
        {live && (
          <button className="live-tag" onClick={() => onChange("lesson")} title="Перейти к уроку">
            <span className="sdot online" />
            Урок идёт{live.className ? ` · ${live.className}` : ""} · с {time}
          </button>
        )}
        <ThemeToggle />
      </div>
    </header>
  );
}

/** Тумблер темы: светлая / тёмная. */
function ThemeToggle() {
  const [theme, setTheme] = useState<Theme>(loadTheme);
  const pick = (t: Theme) => {
    setTheme(t);
    applyTheme(t);
  };
  return (
    <div className="theme-toggle" role="radiogroup" aria-label="Тема">
      <button role="radio" aria-checked={theme === "light"} className={theme === "light" ? "on" : ""} onClick={() => pick("light")} title="Светлая тема">
        <Icon name="sun" size={14} />
      </button>
      <button role="radio" aria-checked={theme === "dark"} className={theme === "dark" ? "on" : ""} onClick={() => pick("dark")} title="Тёмная тема">
        <Icon name="moon" size={14} />
      </button>
    </div>
  );
}
