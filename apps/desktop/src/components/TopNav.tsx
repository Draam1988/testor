export type Section = "lesson" | "tests" | "classes" | "history" | "connect";

const SECTIONS: [Section, string][] = [
  ["lesson", "Урок"],
  ["tests", "Тесты"],
  ["classes", "Классы"],
  ["history", "Журнал"],
  ["connect", "Проверка связи"],
];

/** Верхняя навигация по разделам программы. */
export function TopNav({ current, onChange }: { current: Section; onChange: (s: Section) => void }) {
  return (
    <header className="topnav">
      <h1>Тестор</h1>
      <nav>
        {SECTIONS.map(([id, label]) => (
          <button key={id} className={id === current ? "on" : ""} onClick={() => onChange(id)}>
            {label}
          </button>
        ))}
      </nav>
    </header>
  );
}
