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
    for (const num of ["1. ", "1.", "1) ", "1)", "12: ", "12:", "01. ", "Вопрос 3: ", "Вопрос 3. ", "№4. "]) {
      expect(one(`${num}Сколько?\n*1\n2`).text, num).toBe("Сколько?");
    }
    expect(one("3. 12:4 = ?\n*3\n4").text).toBe("12:4 = ?");
  });

  it("«Ответ: 4» — вариант «4», а не четвёртый", () => {
    const r = one("2 + 2 = ?\n2\n4\n5\n3\nОтвет: 4");
    expect(r.options).toEqual(["2", "*4", "5", "3"]);
    expect(r.warnings).toHaveLength(1);
    // Метка варианта важнее его текста.
    for (const spec of ["1", "1.", "1)"]) {
      const label = one(`Сколько?\n1) 2\n2) 1\nОтвет: ${spec}`);
      expect(label.options, spec).toEqual(["*2", "1"]);
      expect(label.warnings, spec).toHaveLength(spec === "1)" ? 0 : 1); // «1)» — точно метка
    }
    expect(one("Буква?\nа) в\nб) г\nв) д\nОтвет: в.").options).toEqual(["в", "г", "*д"]);
    expect(one("Какие?\n1) 1, 2\n2) 2, 3\n3) 1, 3\nОтвет: 1, 2").options).toEqual(["*1, 2", "*2, 3", "1, 3"]);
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

  it("регистр в ответе важен, если варианты отличаются только им", () => {
    expect(one("Генотип?\nАА\nАа\nаа\nОтвет: аа")).toMatchObject({ options: ["АА", "Аа", "*аа"], warnings: [] });
    expect(one("Газ?\nCo\nCO\nОтвет: CO").options).toEqual(["Co", "*CO"]);
    expect(one("Мощность?\n5 мВт\n5 МВт\nОтвет: 5 МВт").options).toEqual(["5 мВт", "*5 МВт"]);
    expect(one("Газ?\nCo\nCO\nОтвет: co").options).toEqual(["Co", "CO"]);
    expect(one("Столица?\nПариж\nРим\nОтвет: париж").options).toEqual(["*Париж", "Рим"]);
    expect(one("Праздники?\nПасха\nНовый год\nСреда\nОтвет: Пасха, Новый год")).toMatchObject({ options: ["*Пасха", "*Новый год", "Среда"], warnings: [] });
  });

  it("плюс перед меткой варианта — отметка", () => {
    expect(one("Города?\n1) Лондон\n+2) Париж\n*3) Рим")).toMatchObject({ options: ["Лондон", "*Париж", "*Рим"], warnings: [] });
    expect(one("Столица?\n+1) Париж\n2) Лондон")).toMatchObject({ options: ["*Париж", "Лондон"], warnings: [] });
    expect(one("Сколько?\n1) -5\n+2) 6\n3) 7")).toMatchObject({ options: ["-5", "*6", "7"], warnings: [] });
  });

  it("неясное начало остаётся целиком, с замечанием", () => {
    for (const text of ["12: x = 4", "12: (2 + 1) = ?", "8: -2 = ?", "1: 25 + 3 = ?", "1.5 яблок у Маши"]) {
      const r = one(`${text}\n*1\n2`);
      expect(r.text).toBe(text);
      expect(r.warnings, text).toHaveLength(1);
    }
    expect(one("12:4 = ?\n*3\n4").warnings).toEqual([]);
  });

  it("пары с отметками", () => {
    const all = one("Столицы\n+ Франция = Париж\n+ Италия = Рим");
    expect(all.type).toBe("matching");
    expect(all.warnings).toHaveLength(1);
    expect(one("Столицы\n*Франция = Париж\nИталия = Рим\n= Лондон").warnings).toHaveLength(1);
    expect(one("Столицы\n+ Франция = Париж\nИталия = Рим").warnings).toHaveLength(1);
    expect(one("Типы\nтип = a\nтип = b\n= c").type).toBe("matching");
  });

  it("«Ответ:» читается целиком одним способом, двоякое — с замечанием", () => {
    for (const [options, spec, right] of [
      [["2", "4", "5", "3"], "1, 2", ["2", "4"]],
      [["2", "4", "5", "3"], "1, 3", ["2", "5"]],
      [["3", "1", "2", "4"], "3 4", ["3", "4"]],
      [["1", "3", "2"], "2)", ["3"]],
    ] as const) {
      const r = one(`Сколько?\n${options.join("\n")}\nОтвет: ${spec}`);
      expect(r.options, spec).toEqual(options.map((o) => ((right as readonly string[]).includes(o) ? `*${o}` : o)));
      expect(r.warnings, spec).toHaveLength(1);
    }
    expect(one("Сколько?\n1) 5\n+2) 6\nОтвет: 1").warnings).toHaveLength(1);
    expect(one("Сколько?\n1) 5\n+2) 6\nОтвет: 2").warnings).toEqual([]);
  });

  it("«15:a + 3» — пример, «3: В каком году» — номер", () => {
    for (const text of ["15:a + 3 — выражение", "10: y + 2", "24:х, если х — 3"]) {
      const r = one(`${text}\n*1\n2`);
      expect(r.text).toBe(text);
      expect(r.warnings, text).toHaveLength(1);
    }
    expect(one("3: В каком году?\n*1\n2")).toMatchObject({ text: "В каком году?", warnings: [] });
  });

  it("отметки и строка «Ответ» сравниваются целиком", () => {
    expect(one("Сколько?\n1) 5\n+2) 6\n+3) 7\nОтвет: 2").warnings).toHaveLength(1);
    expect(one("Верно?\n*Верно\nНеверно\nОтвет: неверно").warnings).toHaveLength(1);
    expect(one("Верно?\nВерно\n*Неверно\nОтвет: неверно").warnings).toEqual([]);
    const mixed = one("Сколько?\n10\n20\n30\nОтвет: 3 10");
    expect(mixed.options).toEqual(["*10", "20", "*30"]);
    expect(mixed.warnings).toHaveLength(1);
    expect(one("24:ab при a — 3\n*1\n2")).toMatchObject({ text: "24:ab при a — 3", warnings: [expect.any(String)] });
  });
});
