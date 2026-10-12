export type Section = "tests" | "classes" | "connect";

const SECTIONS: [Section, string][] = [
  ["tests", "Тесты"],
  ["classes", "Классы"],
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
