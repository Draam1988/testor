import { describe, expect, it } from "vitest";
import { clozeData, matchingData, orderingData, passageGapIds, shortData } from "@testor/shared";
import {
  addVariant,
  changeType,
  deleteVariant,
  duplicateQuestion,
  duplicateVariant,
  mergeVariantView,
  newGap,
  newQuestion,
  newTest,
  questionIssues,
  renameVariant,
  syncGaps,
  toggleCorrect,
  variantQuestions,
  viewOfVariant,
} from "./model";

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

  it("пропуски: замечания, синхронизация и копия", () => {
    const g1 = newGap({ answers: ["Париж"] });
    const g2 = newGap({ kind: "select", answers: [], options: [], correct: null });
    const q = { ...newQuestion("cloze"), data: { passage: `А {{${g1.id}}} Б {{${g2.id}}}`, gaps: [g1, g2] } };
    expect(questionIssues(q)).toEqual(["У пропуска с выбором нужно минимум 2 варианта"]);
    expect(questionIssues(newQuestion("cloze"))).toEqual(["Нет ни одного пропуска"]);

    const trimmed = syncGaps({ passage: `А {{${g1.id}}}`, gaps: [g1, g2] });
    expect(trimmed.gaps.map((g) => g.id)).toEqual([g1.id]);

    const copy = duplicateQuestion(q);
    const d = clozeData(copy);
    expect(d.gaps.map((g) => g.id)).not.toContain(g1.id);
    expect(passageGapIds(d.passage)).toEqual(d.gaps.map((g) => g.id));
  });

  it("пропуски ↔ другие типы", () => {
    const g1 = newGap({ answers: ["Париж"] });
    const c = { ...newQuestion("cloze"), data: { passage: `Столица — {{${g1.id}}}.`, gaps: [g1] } };
    const s = changeType(c, "single");
    expect(s.text).toBe("Столица — ____.");
    expect(s.options[0].text).toBe("Париж");
    const back = changeType({ ...newQuestion("single"), text: "Текст" }, "cloze");
    expect(clozeData(back).passage).toBe("Текст");
  });

  it("варианты: дублирование, правка вида, удаление", () => {
    const base = newTest();
    base.questions = [{ ...newQuestion(), text: "Реши x²−5x+6=0" }, { ...newQuestion(), text: "Второй" }];
    // Дублирование теста без вариантов: получается «Вариант 1» и копия «Вариант 2».
    const dup = duplicateVariant(base, null);
    expect(dup.doc.variants.map((v) => v.name)).toEqual(["Вариант 1", "Вариант 2"]);
    const [v1, v2] = dup.doc.variants;
    expect(dup.id).toBe(v2.id);
    expect(variantQuestions(dup.doc, v2.id).map((q) => q.text)).toEqual(["Реши x²−5x+6=0", "Второй"]);
    // У копии новые id вопросов.
    expect(v2.questionIds.some((id) => v1.questionIds.includes(id))).toBe(false);

    // Правка во втором варианте не трогает первый.
    const view = viewOfVariant(dup.doc, v2.id);
    const edited = { ...view, questions: view.questions.map((q, i) => (i === 0 ? { ...q, text: "Реши x²+x−12=0" } : q)) };
    const merged = mergeVariantView(dup.doc, v2.id, edited);
    expect(variantQuestions(merged, v1.id)[0].text).toBe("Реши x²−5x+6=0");
    expect(variantQuestions(merged, v2.id)[0].text).toBe("Реши x²+x−12=0");
    expect(merged.questions).toHaveLength(4);

    // Вопрос добавляется в нужный вариант, общий список идёт по порядку вариантов.
    const more = mergeVariantView(merged, v1.id, { ...viewOfVariant(merged, v1.id), questions: [...variantQuestions(merged, v1.id), newQuestion()] });
    expect(variantQuestions(more, v1.id)).toHaveLength(3);
    expect(variantQuestions(more, v2.id)).toHaveLength(2);

    expect(renameVariant(more, v1.id, "Вариант А").variants[0].name).toBe("Вариант А");

    // Новый пустой вариант и удаление: остался один вариант — снова «без вариантов».
    const third = addVariant(more);
    expect(third.doc.variants).toHaveLength(3);
    const two = deleteVariant(third.doc, third.id);
    expect(two.variants).toHaveLength(2);
    const one = deleteVariant(two, v2.id);
    expect(one.variants).toEqual([]);
    expect(one.questions.length).toBe(3);
  });
});
