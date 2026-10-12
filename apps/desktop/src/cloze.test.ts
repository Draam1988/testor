import { describe, expect, it } from "vitest";
import { joinPassage, passageGapIds, splitPassage } from "@testor/shared";

describe("пропуски в тексте", () => {
  it("делит на текст, формулы и пропуски", () => {
    expect(splitPassage("А {{g1}} и $x$ {{g2}}.")).toEqual([
      { kind: "text", value: "А " },
      { kind: "gap", id: "g1" },
      { kind: "text", value: " и " },
      { kind: "math", value: "x" },
      { kind: "text", value: " " },
      { kind: "gap", id: "g2" },
      { kind: "text", value: "." },
    ]);
  });

  it("сборка обратно без потерь", () => {
    for (const s of ["А {{g1}} и $x$ {{g2}}.", "{{a}}{{b}}", "цена 5\\$ {{g}}"]) {
      expect(joinPassage(splitPassage(s))).toBe(s);
    }
  });

  it("метка внутри формулы — не пропуск", () => {
    expect(passageGapIds("$a{{g1}}b$ {{g2}}")).toEqual(["g2"]);
    expect(passageGapIds("{{}} {{ x }}")).toEqual([]);
  });
});
