import { describe, expect, it } from "vitest";
import { newQuestion } from "../model";
import { answerKey, type PaperBody } from "./paperOrder";

const permutations = <T,>(list: T[]): T[][] =>
  list.length < 2 ? [list] : list.flatMap((x, i) => permutations([...list.slice(0, i), ...list.slice(i + 1)]).map((rest) => [x, ...rest]));

describe("печать «Порядка»", () => {
  it("ключ равен записи ученика, верно выстроившего номера, при любом порядке на листе", () => {
    const items = ["весна", "лето", "осень", "зима"].map((text, i) => ({ id: `i${i}`, text, imageId: null }));
    const q = { ...newQuestion("ordering"), data: { items } };
    for (const printed of permutations(items)) {
      const body: PaperBody = { kind: "ordering", items: printed };
      // Ученик ищет на листе «весна», потом «лето»… и пишет напечатанный рядом номер.
      const written = items.map((right) => printed.findIndex((p) => p.text === right.text) + 1).join(", ");
      expect(answerKey(q, body)).toBe(written);
    }
  });
});
