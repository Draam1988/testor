import { describe, expect, it } from "vitest";
import { orderingData, type Question } from "@testor/shared";
import { answerKey, paperQuestion, seededShuffle } from "./paperOrder";
import { newGap, newPair, newPartItem, newQuestion } from "../model";

const choice = (): Question => {
  const q = newQuestion("single");
  q.id = "q";
  q.text = "Вопрос";
  q.options = ["а1", "б2", "в3", "г4", "д5", "е6"].map((text, i) => ({ id: `o${i}`, text, imageId: null, correct: i === 2 }));
  return q;
};

describe("порядок для бумаги", () => {
  it("один seed — один порядок, исходный массив цел", () => {
    const src = [1, 2, 3, 4, 5, 6];
    expect(seededShuffle(src, 7)).toEqual(seededShuffle(src, 7));
    expect(seededShuffle(src, 7)).not.toEqual(seededShuffle(src, 8));
    expect(src).toEqual([1, 2, 3, 4, 5, 6]);
  });

  it("ключ называет букву верного варианта в напечатанном порядке", () => {
    const q = choice();
    for (const seed of [1, 2, 3]) {
      const body = paperQuestion(q, seed, true);
      if (body.kind !== "choice") throw new Error("choice");
      const pos = body.options.findIndex((o) => o.id === "o2");
      expect(answerKey(q, body)).toBe(`${body.options[pos].letter} (в3)`);
    }
    const plain = paperQuestion(q, 5, false);
    expect(answerKey(q, plain)).toBe("В (в3)");
  });

  it("порядок: элементы не совпадают с правильным, ключ — позиции", () => {
    const q = newQuestion("ordering");
    q.data = { items: ["1/4", "1/3", "1/2"].map((text, i) => ({ id: `i${i}`, text, imageId: null })) };
    for (let seed = 1; seed < 15; seed++) {
      const body = paperQuestion(q, seed, false);
      if (body.kind !== "ordering") throw new Error("ordering");
      const ids = body.items.map((i) => i.id);
      expect(ids).not.toEqual(orderingData(q).items.map((i) => i.id));
      // По ключу «позиции в напечатанном порядке» восстанавливается правильная последовательность.
      const key = answerKey(q, body).split(", ").map(Number);
      expect(key.map((n) => ids[n - 1])).toEqual(["i0", "i1", "i2"]);
    }
  });

  it("соответствие: буквы правых и ключ", () => {
    const q = newQuestion("matching");
    q.data = {
      pairs: [
        { ...newPair(), id: "p1", left: "Франция", right: "Париж" },
        { ...newPair(), id: "p2", left: "Италия", right: "Рим" },
      ],
      extras: [{ ...newPartItem(), id: "x1", text: "Лондон" }],
    };
    const body = paperQuestion(q, 3, false);
    if (body.kind !== "matching") throw new Error("matching");
    const l = (id: string) => body.right.find((r) => r.id === id)!.letter;
    expect(answerKey(q, body)).toBe(`1 — ${l("p1")}, 2 — ${l("p2")}`);
    expect(body.right).toHaveLength(3);
  });

  it("пропуски и развёрнутый ответ", () => {
    const g1 = newGap({ answers: ["Париж", "Paris"] });
    const g2 = newGap({ kind: "select", answers: [], options: [{ ...newPartItem(), id: "a", text: "4" }, { ...newPartItem(), id: "b", text: "5" }], correct: "a" });
    const c = { ...newQuestion("cloze"), data: { passage: `Столица — {{${g1.id}}}, 2+2={{${g2.id}}}`, gaps: [g1, g2] } };
    expect(answerKey(c, paperQuestion(c, 1, false))).toBe("Париж / Paris · 4");
    const e = newQuestion("essay");
    expect(answerKey(e, paperQuestion(e, 1, false))).toBe("проверяет учитель");
  });
});
