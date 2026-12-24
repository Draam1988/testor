import { useEffect, useMemo, useState } from "react";
import type { LibraryItem } from "@testor/shared";
import { libraryList } from "../api";
import { filterLibrary, recallFilters, rememberFilters, usageShort, type LibraryFilters } from "../library";
import { LoadError } from "./LoadError";
import { LibraryFilterBar, Level } from "./LibraryFilterBar";

const FILTERS_KEY = "picker";

/** Шаг 1 запуска работы: таблица тестов с фильтрами, выбор строкой. */
export function TestPicker({
  selected,
  onSelect,
  onOpenFile,
}: {
  selected: string | null;
  onSelect: (path: string) => void;
  onOpenFile: () => void;
}) {
  const [items, setItems] = useState<LibraryItem[] | null>(null);
  const [filters, setFilters] = useState<LibraryFilters>(() => recallFilters(FILTERS_KEY));

  const [error, setError] = useState<string | null>(null);

  const load = () => {
    setError(null);
    libraryList()
      .then(setItems)
      .catch((e) => setError(String(e)));
  };
  useEffect(load, []);
  useEffect(() => rememberFilters(FILTERS_KEY, filters), [filters]);

  const shown = useMemo(() => filterLibrary(items ?? [], filters), [items, filters]);

  if (error)
    return (
      <div className="picker">
        <LoadError error={error} onRetry={load} />
        <button className="btn btn-secondary" onClick={onOpenFile}>
          Открыть файл…
        </button>
      </div>
    );
  if (items === null) return <p className="empty-note">Загрузка тестов…</p>;
  if (items.length === 0) {
    return (
      <div className="picker">
        <p className="empty-note">В библиотеке пока нет тестов.</p>
        <button className="btn btn-secondary" onClick={onOpenFile}>
          Открыть файл…
        </button>
      </div>
    );
  }

  return (
    <div className="picker">
      <LibraryFilterBar items={items} filters={filters} onChange={setFilters} autoFocus />
      <div className="picker-list" role="listbox" aria-label="Тесты">
        {shown.map((i) => (
          <button
            key={i.path}
            role="option"
            aria-selected={selected === i.path}
            className={selected === i.path ? "picker-row on" : "picker-row"}
            onClick={() => onSelect(i.path)}
          >
            <span className="lib-title">{i.title.trim() || "Без названия"}</span>
            <span className="muted">{i.subject}</span>
            <span>{i.gradeLevel && `${i.gradeLevel} кл.`}</span>
            <Level difficulty={i.difficulty} short />
            <span className="picker-usage">
              {i.questionCount} вопр. · {usageShort(i)}
            </span>
          </button>
        ))}
        {shown.length === 0 && <p className="empty-note">Под фильтры ничего не подходит.</p>}
      </div>
      <button className="link" onClick={onOpenFile}>
        Открыть файл не из библиотеки…
      </button>
    </div>
  );
}
