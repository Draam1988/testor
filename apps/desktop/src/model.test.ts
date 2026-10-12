import { describe, expect, it } from "vitest";
import { matchingData, orderingData, shortData } from "@testor/shared";
import { changeType, duplicateQuestion, newQuestion, questionIssues, toggleCorrect } from "./model";

describe("типы вопросов", () => {
  it("новый вопрос каждого типа", () => {
    expect(newQuestion("truefalse").options.map((o) => o.text)).toEqual(["Верно", "Неверно"]);
    const s = newQuestion("short");
    expect(s.options).toEqual([]);
    expect(shortData(s)).toEqual({ answers: [""], numeric: false, tolerance: null });
    expect(newQuestion().options).toHaveLength(4);
  });

  it("смена типа переносит, что можно", () => {
    const q = { ...newQuestion("multiple"), text: "Т", points: 2 };
    q.options[0] = { ...q.options[0], text: "0,5", correct: true };
    q.options[1] = { ...q.options[1], text: "1/2", correct: true };
    const s = changeType(q, "short");
    expect([s.text, s.points, s.options.length]).toEqual(["Т", 2, 0]);
    expect(shortData(s)).toEqual({ answers: ["0,5", "1/2"], numeric: true, tolerance: null });
    const back = changeType(s, "single");
    expect(back.options.map((o) => [o.text, o.correct])).toEqual([["0,5", true], ["1/2", false]]);
    expect(changeType(q, "truefalse").options.map((o) => o.text)).toEqual(["Верно", "Неверно"]);
  });

  it("«верно / неверно» — как переключатель", () => {
    const q = newQuestion("truefalse");
    const t = toggleCorrect(toggleCorrect(q, q.options[0].id), q.options[1].id);
    expect(t.options.map((o) => o.correct)).toEqual([false, true]);
  });

  it("замечания по типам", () => {
    const s = { ...newQuestion("short"), text: "?" };
    expect(questionIssues(s)).toEqual(["Не указан верный ответ"]);
    expect(questionIssues({ ...s, data: { answers: ["abc"], numeric: true } })).toEqual(["Числовой ответ записан не числом"]);
    expect(questionIssues({ ...s, data: { answers: ["1/2"] } })).toEqual([]);
  });

  it("соответствие и порядок: новый вопрос и замечания", () => {
    const m = newQuestion("matching");
    expect(matchingData(m).pairs).toHaveLength(3);
    expect(questionIssues({ ...m, text: "?" })).toEqual(["Есть пустая сторона пары"]);
    const o = newQuestion("ordering");
    expect(orderingData(o).items).toHaveLength(3);
    expect(questionIssues({ ...o, text: "?" })).toEqual(["Есть пустой элемент"]);
  });

  it("смена типа переносит тексты в порядок и пары", () => {
    const q = { ...newQuestion("single"), text: "Т" };
    q.options[0] = { ...q.options[0], text: "а", correct: true };
    q.options[1] = { ...q.options[1], text: "б" };
    q.options[2] = { ...q.options[2], text: "в" };
    const o = changeType(q, "ordering");
    expect(orderingData(o).items.map((i) => i.text)).toEqual(["а", "б", "в", ""]);
    const m = changeType(o, "matching");
    expect(matchingData(m).pairs.map((p) => p.left)).toEqual(["а", "б", "в", ""]);
    const back = changeType(m, "multiple");
    expect(back.options.map((x) => x.text)).toEqual(["а", "б", "в", ""]);
    expect(back.options.some((x) => x.correct)).toBe(false);
  });

  it("копия соответствия получает новые id пар и лишних", () => {
    const m = newQuestion("matching");
    (m.data as { extras: unknown }).extras = [{ id: "x1", text: "Л", imageId: null }];
    const copy = duplicateQuestion(m);
    const a = matchingData(m);
    const b = matchingData(copy);
    expect(b.pairs.map((p) => p.id)).not.toEqual(a.pairs.map((p) => p.id));
    expect(b.extras[0].id).not.toBe("x1");
    expect(b.pairs).toHaveLength(3);
  });
});
