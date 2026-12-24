import { describe, expect, it } from "vitest";
import type { Asset, TestDoc } from "@testor/shared";
import { attachImage, newQuestion, shortcutLetter } from "./model";

const asset = { mime: "image/png", data: "AA==" } as Asset;

describe("картинка в вопросе", () => {
  const q = newQuestion("single");
  const doc = { questions: [q], assets: {}, variants: [] } as unknown as TestDoc;

  it("не откатывает набранное, пока она сжималась", () => {
    const typed = { ...doc, questions: [{ ...q, text: "набрано позже" }] };
    const next = attachImage(typed, q.id, asset, (now, imageId) => ({ ...now, imageId }));
    expect(next.questions[0].text).toBe("набрано позже");
    expect(next.assets[next.questions[0].imageId!]).toBe(asset);
  });

  it("удалённый вопрос или вариант не оставляет в тесте лишней картинки", () => {
    expect(attachImage(doc, "нет", asset, (now, imageId) => ({ ...now, imageId }))).toBe(doc);
    const gone = attachImage(doc, q.id, asset, (now, imageId) => ({
      ...now,
      options: now.options.map((o) => (o.id === "нет" ? { ...o, imageId } : o)),
    }));
    expect(gone).toBe(doc);
  });
});

it("сочетания клавиш не зависят от раскладки", () => {
  expect(shortcutLetter({ key: "я", code: "KeyZ" })).toBe("z");
  expect(shortcutLetter({ key: "Ы", code: "KeyS" })).toBe("s");
  // Немецкая раскладка: Z и Y переставлены — верна буква, а не место клавиши.
  expect(shortcutLetter({ key: "z", code: "KeyY" })).toBe("z");
  expect(shortcutLetter({ key: "Enter", code: "Enter" })).not.toMatch(/^[szy]$/);
});
