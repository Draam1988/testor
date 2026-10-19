import { describe, expect, it } from "vitest";
import type { LibraryItem } from "@testor/shared";
import { EMPTY_FILTERS, filterLibrary, optionsOf, usageText } from "./library";

const item = (title: string, over: Partial<LibraryItem> = {}): LibraryItem => ({
  path: `/t/${title}.test`,
  title,
  subject: "",
  gradeLevel: "",
  difficulty: "",
  questionCount: 5,
  variantCount: 1,
  updatedAt: 0,
  usage: { count: 0, lastAt: null, lastClass: null },
  ...over,
});

const items = [
  item("Дроби", { subject: "Математика", gradeLevel: "5", difficulty: "basic" }),
  item("Уравнения", { subject: "математика", gradeLevel: "7", difficulty: "hard", usage: { count: 2, lastAt: 0, lastClass: "7Б" } }),
  item("Ёжики", { subject: "Биология", gradeLevel: "5" }),
];
const titles = (f: Partial<typeof EMPTY_FILTERS>) => filterLibrary(items, { ...EMPTY_FILTERS, ...f }).map((i) => i.title);

describe("filterLibrary", () => {
  it("без фильтров — всё", () => expect(titles({})).toHaveLength(3));
  it("поиск по названию и предмету, без учёта регистра и ё", () => {
    expect(titles({ query: "ежи" })).toEqual(["Ёжики"]);
    expect(titles({ query: "МАТЕМ" })).toEqual(["Дроби", "Уравнения"]);
  });
  it("предмет и класс", () => {
    expect(titles({ subject: "Математика" })).toEqual(["Дроби", "Уравнения"]);
    expect(titles({ gradeLevel: "5" })).toEqual(["Дроби", "Ёжики"]);
    expect(titles({ subject: "Математика", gradeLevel: "5" })).toEqual(["Дроби"]);
  });
  it("сложность: несколько галочек; тест без сложности не подходит", () => {
    expect(titles({ difficulties: ["basic", "hard"] })).toEqual(["Дроби", "Уравнения"]);
    expect(titles({ difficulties: ["medium"] })).toEqual([]);
  });
  it("новые / проводились", () => {
    expect(titles({ usage: "new" })).toEqual(["Дроби", "Ёжики"]);
    expect(titles({ usage: "used" })).toEqual(["Уравнения"]);
  });
});

describe("optionsOf / usageText", () => {
  it("варианты без дублей по регистру, классы по номеру", () => {
    expect(optionsOf(items, "subject")).toEqual(["Биология", "Математика"]);
    expect(optionsOf([...items, item("x", { gradeLevel: "10" })], "gradeLevel")).toEqual(["5", "7", "10"]);
  });
  it("текст использования", () => {
    expect(usageText(items[0])).toBe("новый");
    expect(usageText(items[1])).toMatch(/^2 раза · последний .+, 7Б$/);
    expect(usageText(item("x", { usage: { count: 1, lastAt: null, lastClass: null } }))).toBe("1 раз");
  });
});
