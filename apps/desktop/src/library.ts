// Фильтры библиотеки тестов — общие для вкладки «Тесты» и окна запуска работы.
import type { Difficulty, LibraryItem } from "@testor/shared";

export interface LibraryFilters {
  query: string;
  /** "" — любой. */
  subject: string;
  gradeLevel: string;
  /** Пусто — любая сложность. */
  difficulties: Exclude<Difficulty, "">[];
  usage: "all" | "new" | "used";
}

export const EMPTY_FILTERS: LibraryFilters = {
  query: "",
  subject: "",
  gradeLevel: "",
  difficulties: [],
  usage: "all",
};

const norm = (s: string) => s.trim().toLowerCase().replace(/ё/g, "е");

export function filterLibrary(items: LibraryItem[], f: LibraryFilters): LibraryItem[] {
  const q = norm(f.query);
  return items.filter(
    (i) =>
      (!q || norm(i.title).includes(q) || norm(i.subject).includes(q)) &&
      (!f.subject || norm(i.subject) === norm(f.subject)) &&
      (!f.gradeLevel || norm(i.gradeLevel) === norm(f.gradeLevel)) &&
      (f.difficulties.length === 0 || (i.difficulty !== "" && f.difficulties.includes(i.difficulty))) &&
      (f.usage === "all" || (f.usage === "new" ? i.usage.count === 0 : i.usage.count > 0)),
  );
}

export const isFiltered = (f: LibraryFilters) =>
  !!(f.query || f.subject || f.gradeLevel || f.difficulties.length || f.usage !== "all");

/** Варианты для выпадающих списков: уникальные непустые значения, по алфавиту (классы — по номеру). */
export function optionsOf(items: LibraryItem[], key: "subject" | "gradeLevel"): string[] {
  const seen = new Map<string, string>();
  for (const i of items) {
    const v = i[key].trim();
    if (v && !seen.has(norm(v))) seen.set(norm(v), v);
  }
  return [...seen.values()].sort((a, b) => a.localeCompare(b, "ru", { numeric: true }));
}

const times = (n: number) => `${n} ${n % 10 >= 2 && n % 10 <= 4 && (n % 100 < 12 || n % 100 > 14) ? "раза" : "раз"}`;

/** «2 раза · последний 11 окт., 5А», «1 раз · 7 окт.» или «новый». */
export function usageText(i: LibraryItem): string {
  const { count, lastAt, lastClass } = i.usage;
  if (count === 0) return "новый";
  const date = lastAt !== null ? new Date(lastAt).toLocaleDateString("ru-RU", { day: "numeric", month: "short" }) : "";
  const last = [date, lastClass].filter(Boolean).join(", ");
  return [times(count), last && (count > 1 ? `последний ${last}` : last)].filter(Boolean).join(" · ");
}

/** Коротко: «2 раза» или «новый». */
export const usageShort = (i: LibraryItem) => (i.usage.count === 0 ? "новый" : times(i.usage.count));

/**
 * Фильтры помнятся, пока программа открыта (переходы между вкладками), и сбрасываются
 * при перезапуске — иначе забытый фильтр прячет только что созданный тест.
 */
const remembered = new Map<string, LibraryFilters>();
export function rememberFilters(key: string, f: LibraryFilters) {
  remembered.set(key, { ...f, query: "" });
}
export const recallFilters = (key: string): LibraryFilters => remembered.get(key) ?? EMPTY_FILTERS;
