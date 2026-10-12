import { useEffect, useMemo, useRef, useState } from "react";
import type { LibraryItem } from "@testor/shared";
import { libraryList } from "../api";
import { filterLibrary, recallFilters, rememberFilters, usageText, type LibraryFilters } from "../library";
import { LibraryFilterBar, TestTags } from "./LibraryFilterBar";

const FILTERS_KEY = "picker";

/** Выбор теста для запуска: фильтры сужают выпадающий список. */
export function TestPicker({ onPick, onOpenFile }: { onPick: (path: string) => void; onOpenFile: () => void }) {
  const [items, setItems] = useState<LibraryItem[] | null>(null);
  const [filters, setFilters] = useState<LibraryFilters>(() => recallFilters(FILTERS_KEY));
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);

  useEffect(() => {
    libraryList()
      .then(setItems)
      .catch(() => setItems([]));
  }, []);

  useEffect(() => rememberFilters(FILTERS_KEY, filters), [filters]);

  // Клик мимо списка — закрыть.
  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent) => !box.current?.contains(e.target as Node) && setOpen(false);
    document.addEventListener("mousedown", onDown);
    return () => document.removeEventListener("mousedown", onDown);
  }, [open]);

  const shown = useMemo(() => filterLibrary(items ?? [], filters), [items, filters]);

  if (items === null) return <p className="muted small">Загрузка тестов…</p>;
  if (items.length === 0) {
    return (
      <div className="picker-empty">
        <span className="muted">В библиотеке пока нет тестов.</span>
        <button className="ghost" onClick={onOpenFile}>
          Открыть файл…
        </button>
      </div>
    );
  }

  return (
    <div className="picker">
      <LibraryFilterBar items={items} filters={filters} onChange={(f) => { setFilters(f); setOpen(true); }} />
      <div className="picker-box" ref={box}>
        <button className="picker-toggle" onClick={() => setOpen(!open)} aria-expanded={open}>
          <span>Выберите тест</span>
          <span className="muted small">
            {shown.length === items.length ? `всего ${items.length}` : `подходит ${shown.length} из ${items.length}`} ▾
          </span>
        </button>
        {open && (
          <ul className="picker-list" role="listbox">
            {shown.map((i) => (
              <li key={i.path}>
                <button role="option" onClick={() => onPick(i.path)}>
                  <span className="picker-title">{i.title.trim() || "Без названия"}</span>
                  <TestTags item={i} />
                  <span className="muted small picker-usage">
                    {i.questionCount} вопр. · {usageText(i)}
                  </span>
                </button>
              </li>
            ))}
            {shown.length === 0 && <li className="muted small picker-none">Под фильтры ничего не подходит</li>}
          </ul>
        )}
      </div>
      <button className="linklike small" onClick={onOpenFile}>
        Открыть файл не из библиотеки…
      </button>
    </div>
  );
}
