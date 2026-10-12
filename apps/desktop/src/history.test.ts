import { describe, expect, it } from "vitest";
import { History, singleStringChange } from "./history";

describe("история правок", () => {
  it("отмена и повтор", () => {
    const h = new History("a");
    h.push("b");
    h.push("c");
    expect(h.undo()).toBe("b");
    expect(h.undo()).toBe("a");
    expect(h.undo()).toBe(null);
    expect(h.redo()).toBe("b");
    h.push("x"); // новая правка обрывает «повтор»
    expect(h.redo()).toBe(null);
  });

  it("набор текста в одном поле — один шаг", () => {
    const h = new History("");
    h.push("П", { group: "q1.text", at: 0 });
    h.push("Пр", { group: "q1.text", at: 300 });
    h.push("При", { group: "q1.text", at: 600 });
    h.push("Привет", { group: "q2.text", at: 900 }); // другое поле — новый шаг
    expect(h.undo()).toBe("При");
    expect(h.undo()).toBe("");
  });

  it("пауза больше секунды — новый шаг", () => {
    const h = new History("");
    h.push("a", { group: "t", at: 0 });
    h.push("ab", { group: "t", at: 1500 });
    expect(h.undo()).toBe("a");
  });

  it("не больше 100 шагов", () => {
    const h = new History(0);
    for (let i = 1; i <= 150; i++) h.push(i);
    let n = 0;
    while (h.undo() !== null) n++;
    expect(n).toBe(100);
  });

  it("одна изменённая строка — ключ группы", () => {
    const a = { text: "При", options: [{ id: "x", text: "a" }], points: 1 };
    expect(singleStringChange(a, { ...a, text: "Прив" })).toBe(".text");
    expect(singleStringChange(a, { ...a, options: [{ id: "x", text: "ab" }] })).toBe(".options[0].text");
    expect(singleStringChange(a, { ...a, points: 2 })).toBe(null);
    expect(singleStringChange(a, { ...a, options: [] })).toBe(null);
    expect(singleStringChange(a, { ...a, text: "x", options: [{ id: "x", text: "b" }] })).toBe(null);
  });
});
