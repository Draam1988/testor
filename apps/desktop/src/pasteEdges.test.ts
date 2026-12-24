import { describe, expect, it } from "vitest";
import { pastedParts } from "./model";

const math = (text: string) => pastedParts(text).filter((p) => p.kind === "math").map((p) => p.value);

it("цены с любым тире и подряд — не формулы", () => {
  for (const plain of ["от $5–$7 за кг", "US$5 and US$7", "$5; $7;$9", "$5 — $7"]) expect(pastedParts(plain)).toEqual([{ kind: "text", value: plain }]);
});

it("формула вплотную между числами", () => {
  expect(math("2$\\times$3$\\times$4")).toEqual(["\\times", "\\times"]);
  expect(math("5$\\cdot$3 = 15, 10$^2$3")).toEqual(["\\cdot", "^2"]);
});

it("русские индексы и двойные доллары", () => {
  expect(math("Найдите $S_{бок}$ при $h=2$, $v_{\\text{ср}}$ и $\\mathrm{НОД}(a, b)$")).toEqual(["S_{бок}", "h=2", "v_{\\text{ср}}", "\\mathrm{НОД}(a, b)"]);
  expect(pastedParts("$$x^2$$")).toEqual([{ kind: "math", value: "x^2" }]);
  expect(math("$5 рублей и $7")).toEqual([]);
});

describe("вставка: русские названия и двойные доллары", () => {
  const kinds = (text: string) => pastedParts(text).map((p) => p.kind + ":" + p.value);
  it("становятся формулами", () => {
    expect(kinds("$$ x^2 $$")).toEqual(["math:x^2"]);
    expect(kinds("$\\operatorname{НОД}(a,b)$")).toEqual(["math:\\operatorname{НОД}(a,b)"]);
    expect(kinds("$S_б$")).toEqual(["math:S_б"]);
  });
  it("цены остаются текстом", () => {
    expect(kinds("от $5 до $7")).toEqual(["text:от $5 до $7"]);
    expect(kinds("$$ $$")).toEqual(["text:$$ $$"]);
  });
});
