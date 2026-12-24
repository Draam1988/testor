import { describe, expect, it } from "vitest";
import { parseQuickInput } from "./quickInput";

const one = (text: string) => {
  const [{ question: q, warnings }] = parseQuickInput(text);
  return { text: q.text, type: q.type, options: q.options.map((o) => (o.correct ? `*${o.text}` : o.text)), warnings };
};

describe("быстрый ввод: неоднозначные записи", () => {
  it("варианты с «=» и отмеченным верным — выбор, а не соответствие", () => {
    expect(one("Решите\nx = 1\n*x = 2\nx = 3")).toMatchObject({ type: "single", options: ["x = 1", "*x = 2", "x = 3"], warnings: [] });
    expect(one("Решите\nа) x = 1\nб) y = 2\nОтвет: б")).toMatchObject({ type: "single", options: ["x = 1", "*y = 2"], warnings: [] });
    expect(one("Решите\nx = 1\nx = 2")).toMatchObject({ type: "single", warnings: ["Не отмечен правильный ответ"] });
  });

  it("начало примера — не номер вопроса", () => {
    for (const text of ["12:4 = ?", "12 : 4 = ?", "12: 4 = ?", "0.5 + 0.5 = ?", "0.(3) + 1 = ?", "1.5 · 2 = ?"]) {
      expect(one(`${text}\n*1\n2`).text).toBe(text);
    }
    for (const num of ["1. ", "1.", "1) ", "1)", "12: ", "Вопрос 3: ", "Вопрос 3. ", "№4. "]) {
      expect(one(`${num}Сколько?\n*1\n2`).text, num).toBe("Сколько?");
    }
    expect(one("3. 12:4 = ?\n*3\n4").text).toBe("12:4 = ?");
  });

  it("«Ответ: 4» — вариант «4», а не четвёртый", () => {
    const r = one("2 + 2 = ?\n2\n4\n5\n3\nОтвет: 4");
    expect(r.options).toEqual(["2", "*4", "5", "3"]);
    expect(r.warnings).toHaveLength(1);
    // Метка варианта важнее его текста.
    expect(one("Сколько?\n1) 2\n2) 1\nОтвет: 1")).toMatchObject({ options: ["*2", "1"], warnings: [] });
  });

  it("ответ текстом варианта", () => {
    expect(one("Столица?\nЛондон\nПариж\nОтвет: Париж")).toMatchObject({ options: ["Лондон", "*Париж"], warnings: [] });
    expect(one("Половина?\n0,5\n5\n1/2\nОтвет: 0,5; 1/2")).toMatchObject({ type: "multiple", options: ["*0,5", "5", "*1/2"], warnings: [] });
  });

  it("«+3» — число со знаком, если верный отмечен иначе", () => {
    expect(one("Корень?\n+3\n*-3")).toMatchObject({ options: ["+3", "*-3"], warnings: [] });
    expect(one("Корень?\n*+3\n5")).toMatchObject({ options: ["*+3", "5"], warnings: [] });
    expect(one("Корень?\nа) +3\nб) 5\nОтвет: а")).toMatchObject({ options: ["*+3", "5"], warnings: [] });
    expect(one("Корень?\n+3\n-3")).toMatchObject({ options: ["+3", "-3"], warnings: ["Не отмечен правильный ответ"] });
    const guess = one("Сколько?\n2\n+3");
    expect(guess.options).toEqual(["2", "*3"]);
    expect(guess.warnings).toHaveLength(1);
    expect(one("Сколько?\n2\n+ 3")).toMatchObject({ options: ["2", "*3"], warnings: [] });
  });
});
