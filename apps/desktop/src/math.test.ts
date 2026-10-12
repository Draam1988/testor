import { describe, expect, it } from "vitest";
import { hasMath, joinMath, mathToPlain, splitMath } from "@testor/shared";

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
    expect(hasMath("1/2")).toBe(false);
    expect(hasMath("$x$")).toBe(true);
    expect(mathToPlain("Найдите $\\frac{1}{2}$")).toBe("Найдите (1)/(2)");
  });
});
