import { describe, expect, it } from "vitest";
import { hasMath, joinMath, mathToPlain, splitMath, splitMathWithFractions } from "@testor/shared";

describe("формулы в тексте", () => {
  it("делит на текст и формулы", () => {
    expect(splitMath("Найдите $\\frac{1}{2}$ и $x^2$.")).toEqual([
      { kind: "text", value: "Найдите " },
      { kind: "math", value: "\\frac{1}{2}" },
      { kind: "text", value: " и " },
      { kind: "math", value: "x^2" },
      { kind: "text", value: "." },
    ]);
  });

  it("экранированный и незакрытый доллар — текст", () => {
    expect(splitMath("Цена 5\\$ и 3$")).toEqual([{ kind: "text", value: "Цена 5$ и 3$" }]);
    expect(splitMath("$$")).toEqual([]);
    expect(splitMath("$a\\$b$")).toEqual([{ kind: "math", value: "a\\$b" }]);
  });

  it("сборка обратно — без потерь", () => {
    for (const s of ["Найдите $\\frac{1}{2}$ и $x^2$.", "Цена 5\\$", "a\nb $y$"]) {
      expect(joinMath(splitMath(s))).toBe(s);
    }
    expect(joinMath([{ kind: "text", value: "5$" }])).toBe("5\\$");
  });

  it("признак и текстовая замена", () => {
    expect(hasMath("1/2")).toBe(true);
    expect(hasMath("$x$")).toBe(true);
    expect(mathToPlain("Найдите $\\frac{1}{2}$")).toBe("Найдите (1)/(2)");
  });

  it("для показа превращает простые дроби в формулы, не меняя исходный текст", () => {
    expect(splitMathWithFractions("Дроби 2/3 и $\\frac{1}{4}$")).toEqual([
      { kind: "text", value: "Дроби " },
      { kind: "math", value: "\\frac{2}{3}" },
      { kind: "text", value: " и " },
      { kind: "math", value: "\\frac{1}{4}" },
    ]);
  });

  it("степень без $…$ показывает формулой — всю запись вокруг неё", () => {
    expect(splitMathWithFractions("a^2-2ab+b^2")).toEqual([{ kind: "math", value: "a^2-2ab+b^2" }]);
    expect(hasMath("a^2")).toBe(true);
  });

  it("слова и знаки препинания вокруг степени остаются текстом", () => {
    expect(splitMathWithFractions("Чему равно 2^3?")).toEqual([
      { kind: "text", value: "Чему равно " },
      { kind: "math", value: "2^3" },
      { kind: "text", value: "?" },
    ]);
    expect(splitMathWithFractions("равно (a+b)^2)")).toEqual([
      { kind: "text", value: "равно " },
      { kind: "math", value: "(a+b)^2" },
      { kind: "text", value: ")" },
    ]);
    expect(splitMathWithFractions("Дроби 1/2 и 2^3, а также")).toEqual([
      { kind: "text", value: "Дроби " },
      { kind: "math", value: "\\frac{1}{2}" },
      { kind: "text", value: " и " },
      { kind: "math", value: "2^3" },
      { kind: "text", value: ", а также" },
    ]);
    // Дробь сразу за степенью не теряет числитель.
    expect(splitMathWithFractions("2^3 + 1/2")).toEqual([
      { kind: "math", value: "2^3" },
      { kind: "text", value: " + " },
      { kind: "math", value: "\\frac{1}{2}" },
    ]);
  });

  it("не степень — остаётся текстом", () => {
    for (const s of ["x ^ 2", "a^", "^2", "строка ^^", "Число 34", "м^3"]) {
      expect(splitMathWithFractions(s)).toEqual([{ kind: "text", value: s }]);
      expect(hasMath(s)).toBe(false);
    }
  });

  it("текстовая замена: степень — верхним индексом", () => {
    expect(mathToPlain("Найдите $x^{10}$ и $x^2$")).toBe("Найдите x¹⁰ и x²");
    expect(mathToPlain("a^2-2ab+b^2")).toBe("a²-2ab+b²");
    expect(mathToPlain("$a_{12}+b_n$")).toBe("a₁₂+bₙ");
    // Показателя нет в Юникоде — как было; в обычном тексте индекс не трогаем.
    expect(mathToPlain("$x^{\\alpha}$")).toBe("x^\\alpha");
    expect(mathToPlain("file_name.txt")).toBe("file_name.txt");
  });
});
