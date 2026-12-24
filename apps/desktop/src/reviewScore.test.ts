import { expect, it } from "vitest";
import { editMark, parseReviewScore, type Marks } from "./reviewScore";

it("балл за развёрнутый ответ", () => {
  expect(parseReviewScore("1,5", 3)).toBe(1.5);
  expect(parseReviewScore(" 0 ", 3)).toBe(0);
  expect(parseReviewScore("2,25", 2.25)).toBe(2.25);
  for (const bad of ["", " ", "1,2", "-1", "4", "abc", "Infinity"]) expect(parseReviewScore(bad, 3)).toBeNull();
});

it("несохранённое помнится по ответам, а возврат к сохранённому его снимает", () => {
  const saved = { score: "1", comment: "" };
  let marks: Marks = editMark({}, "a", saved, { comment: "хорошо" });
  marks = editMark(marks, "b", { score: "", comment: "" }, { score: "2" });
  expect(marks).toEqual({ a: { score: "1", comment: "хорошо" }, b: { score: "2", comment: "" } });
  expect(Object.keys(editMark(marks, "a", saved, { comment: "" }))).toEqual(["b"]);
});
