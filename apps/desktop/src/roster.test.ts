import { describe, expect, it } from "vitest";
import { parseRoster } from "./roster";

describe("parseRoster", () => {
  it("строка — ученик, нумерация и лишние пробелы убираются", () => {
    expect(parseRoster("1. Иванов  Иван\n2) Петрова Анна\n\n  Сидоров Олег  ")).toEqual([
      "Иванов Иван",
      "Петрова Анна",
      "Сидоров Олег",
    ]);
  });

  it("таблица из Excel: колонка номеров, раздельные фамилия и имя, заголовок", () => {
    expect(parseRoster("№\tФамилия\tИмя\n1\tИванов\tИван\n2\tПетрова\tАнна")).toEqual([
      "Иванов Иван",
      "Петрова Анна",
    ]);
  });

  it("CSV через точку с запятой и заголовок «ФИО»", () => {
    expect(parseRoster("№;ФИО\r\n1;Иванов Иван Петрович\r\n")).toEqual(["Иванов Иван Петрович"]);
  });

  it("пустой текст", () => {
    expect(parseRoster(" \n\t\n")).toEqual([]);
  });
});
