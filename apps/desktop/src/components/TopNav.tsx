export type Section = "lesson" | "tests" | "classes" | "history" | "connect";

const SECTIONS: [Section, string][] = [
  ["lesson", "Урок"],
  ["tests", "Тесты"],
  ["classes", "Классы"],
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
      {live && (
        <button className="live-tag" onClick={() => onChange("lesson")} title="Перейти к уроку">
          <span className="sdot online" />
          Урок идёт{live.className ? ` · ${live.className}` : ""} · с {time}
        </button>
      )}
    </header>
  );
}
