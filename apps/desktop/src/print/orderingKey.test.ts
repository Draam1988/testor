import { describe, expect, it } from "vitest";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { newQuestion, newTest } from "../model";
import { answerKey, paperQuestion, type PaperBody } from "./paperOrder";
import { PrintView } from "./PrintView";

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

  it("об одинаковых элементах сказано в ключе, лист не показывает готовый ответ", () => {
    const items = ["А", "Б", "А"].map((text, i) => ({ id: `i${i}`, text, imageId: null }));
    const q = { ...newQuestion("ordering"), data: { items } };
    expect(answerKey(q, { kind: "ordering", items: [...items].reverse() })).toBe("3, 2, 1 (одинаковые можно менять местами)");
    for (let seed = 0; seed < 50; seed++) {
      const body = paperQuestion(q, seed, false);
      expect(body.kind === "ordering" && body.items.map((i) => i.text).join("")).not.toBe("АБА");
    }
  });

  it("на листе у каждого элемента номер и есть место для ответа", () => {
    const items = ["весна", "лето", "осень"].map((text, i) => ({ id: `i${i}`, text, imageId: null }));
    const doc = { ...newTest(), questions: [{ ...newQuestion("ordering"), text: "Времена года", data: { items } }] };
    const html = renderToStaticMarkup(createElement(PrintView, { doc, onClose: () => {} }));
    const sheet = html.slice(html.indexOf("Времена года"), html.indexOf("Ключ ·")).replace(/<[^>]+>/g, " ").replace(/\s+/g, " ");
    for (const n of [1, 2, 3]) expect(sheet).toMatch(new RegExp(`${n}[.)]? (весна|лето|осень)`));
    expect(sheet).toContain("Порядок:");
  });
});
