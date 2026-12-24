import { describe, expect, it } from "vitest";
import { shortData } from "@testor/shared";
import { looksNumeric, newQuestion, questionIssues } from "./model";

describe("краткий ответ: точная запись", () => {
  it("читается только из true и отключает требование числа", () => {
    expect(shortData({ data: { answers: ["1/2"], exact: true } }).exact).toBe(true);
    expect("exact" in shortData({ data: { answers: ["1/2"], exact: "да" } })).toBe(false);
    const q = { ...newQuestion("short"), text: "Дата", data: { answers: ["1 мая"], numeric: true, exact: true } };
    expect(questionIssues(q)).toEqual([]);
  });

  it("числа узнаются так же, как при проверке", () => {
    for (const s of ["+5", "1 000 000", "1 000,5", "0,5.", "— 3", "‑3", "5,", "½", "1½", "1 1/2", "1/2.5"]) expect(looksNumeric(s), s).toBe(true);
    for (const s of ["5 кг", "1.2.3", "+-5", "", "1 5", "1/0", "1 00,5", "1000 000", "."]) expect(looksNumeric(s), s).toBe(false);
  });
});
