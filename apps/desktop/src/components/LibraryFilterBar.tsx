import { DIFFICULTY_LABEL, type Difficulty, type LibraryItem } from "@testor/shared";
import { EMPTY_FILTERS, isFiltered, optionsOf, type LibraryFilters } from "../library";

const DIFFICULTIES = Object.entries(DIFFICULTY_LABEL) as [Exclude<Difficulty, "">, string][];

/** Поиск и фильтры библиотеки: предмет, класс, сложность, новые / проводились. */
export function LibraryFilterBar({
  items,
  filters,
  onChange,
  autoFocus,
}: {
  items: LibraryItem[];
  filters: LibraryFilters;
  onChange: (f: LibraryFilters) => void;
  autoFocus?: boolean;
}) {
  const subjects = optionsOf(items, "subject");
  const grades = optionsOf(items, "gradeLevel");
  const set = (patch: Partial<LibraryFilters>) => onChange({ ...filters, ...patch });

  return (
    <div className="filters">
      <input
        className="filter-search"
        type="search"
        placeholder="Поиск по названию"
        value={filters.query}
        autoFocus={autoFocus}
        onChange={(e) => set({ query: e.target.value })}
      />
      <select value={filters.subject} onChange={(e) => set({ subject: e.target.value })} title="Предмет">
        <option value="">Все предметы</option>
        {subjects.map((s) => (
          <option key={s} value={s}>
            {s}
          </option>
        ))}
      </select>
      <select value={filters.gradeLevel} onChange={(e) => set({ gradeLevel: e.target.value })} title="Класс">
        <option value="">Все классы</option>
        {grades.map((g) => (
          <option key={g} value={g}>
            {g} класс
          </option>
        ))}
      </select>
      <div className="chips" role="group" aria-label="Сложность">
        {DIFFICULTIES.map(([id, label]) => {
          const on = filters.difficulties.includes(id);
          return (
            <label key={id} className={on ? `chip on d-${id}` : "chip"}>
              <input
                type="checkbox"
                checked={on}
                onChange={() =>
                  set({ difficulties: on ? filters.difficulties.filter((d) => d !== id) : [...filters.difficulties, id] })
                }
              />
              {label}
            </label>
          );
        })}
      </div>
      <div className="segmented small" role="radiogroup" aria-label="Использование">
        {(
          [
            ["all", "Все"],
            ["new", "Новые"],
            ["used", "Проводились"],
          ] as const
        ).map(([id, label]) => (
          <button key={id} role="radio" aria-checked={filters.usage === id} className={filters.usage === id ? "on" : ""} onClick={() => set({ usage: id })}>
            {label}
          </button>
        ))}
      </div>
      {isFiltered(filters) && (
        <button className="linklike" onClick={() => onChange(EMPTY_FILTERS)}>
          Сбросить
        </button>
      )}
    </div>
  );
}

/** Метки теста: предмет, класс, сложность. */
export function TestTags({ item }: { item: Pick<LibraryItem, "subject" | "gradeLevel" | "difficulty"> }) {
  return (
    <span className="tags">
      {item.subject && <span className="tag">{item.subject}</span>}
      {item.gradeLevel && <span className="tag">{item.gradeLevel} кл.</span>}
      {item.difficulty && <span className={`tag d-${item.difficulty}`}>{DIFFICULTY_LABEL[item.difficulty]}</span>}
    </span>
  );
}
