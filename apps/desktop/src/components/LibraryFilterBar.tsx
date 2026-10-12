import { DIFFICULTY_LABEL, type Difficulty, type LibraryItem } from "@testor/shared";
import { EMPTY_FILTERS, isFiltered, optionsOf, type LibraryFilters } from "../library";
import { Icon } from "./Icon";

const DIFFICULTIES = Object.entries(DIFFICULTY_LABEL) as [Exclude<Difficulty, "">, string][];
const ROMAN: Record<string, string> = { basic: "I", medium: "II", hard: "III" };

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
      <label className="underline filter-search">
        <Icon name="search" size={16} />
        <input
          type="search"
          placeholder="Поиск по названию"
          value={filters.query}
          autoFocus={autoFocus}
          onChange={(e) => set({ query: e.target.value })}
        />
      </label>
      <select
        className={filters.subject ? "select on" : "select"}
        value={filters.subject}
        onChange={(e) => set({ subject: e.target.value })}
        title="Предмет"
      >
        <option value="">Все предметы</option>
        {subjects.map((s) => (
          <option key={s} value={s}>
            {s}
          </option>
        ))}
      </select>
      <select
        className={filters.gradeLevel ? "select on" : "select"}
        value={filters.gradeLevel}
        onChange={(e) => set({ gradeLevel: e.target.value })}
        title="Класс"
      >
        <option value="">Все классы</option>
        {grades.map((g) => (
          <option key={g} value={g}>
            {g} класс
          </option>
        ))}
      </select>
      <div className="seg" role="group" aria-label="Сложность">
        {DIFFICULTIES.map(([id, label]) => {
          const on = filters.difficulties.includes(id);
          return (
            <button
              key={id}
              className={on ? "on" : ""}
              aria-pressed={on}
              onClick={() =>
                set({ difficulties: on ? filters.difficulties.filter((d) => d !== id) : [...filters.difficulties, id] })
              }
            >
              {label}
            </button>
          );
        })}
      </div>
      <div className="seg" role="radiogroup" aria-label="Использование">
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
        <button className="link" onClick={() => onChange(EMPTY_FILTERS)}>
          Сбросить
        </button>
      )}
    </div>
  );
}

/** Сложность: римская цифра золотом + слово. */
export function Level({ difficulty, short }: { difficulty: Difficulty; short?: boolean }) {
  if (!difficulty) return <span className="level muted">{short ? "—" : "не указан"}</span>;
  return (
    <span className="level">
      <span className="roman">{ROMAN[difficulty]}</span>
      {!short && <span className="level-word">{DIFFICULTY_LABEL[difficulty]}</span>}
    </span>
  );
}
