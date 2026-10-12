import { describe, expect, it } from "vitest";
import { clozeData, matchingData } from "@testor/shared";
import { parseQuickInput } from "./quickInput";

const summary = (text: string) =>
  parseQuickInput(text).map(({ question: q, warnings }) => ({
    text: q.text,
    type: q.type,
    points: q.points,
    options: q.options.map((o) => (o.correct ? `*${o.text}` : o.text)),
    warnings,
  }));

describe("parseQuickInput", () => {
  it("простой формат: пустая строка между вопросами, * у правильного", () => {
    expect(
      summary(`1. Чему равно 1/2 + 1/4?
*3/4
2/6
1/6

2. Столица Франции?
Лондон
+Париж`),
    ).toEqual([
      { text: "Чему равно 1/2 + 1/4?", type: "single", points: 1, options: ["*3/4", "2/6", "1/6"], warnings: [] },
      { text: "Столица Франции?", type: "single", points: 1, options: ["Лондон", "*Париж"], warnings: [] },
    ]);
  });

  it("буквенные варианты и строка «Ответ», несколько правильных, баллы", () => {
    expect(
      summary(`Какие дроби равны 1/2? (2 балла)
а) 2/4
б) 3/5
в) 5/10
Ответ: а, в`),
    ).toEqual([
      { text: "Какие дроби равны 1/2?", type: "multiple", points: 2, options: ["*2/4", "3/5", "*5/10"], warnings: [] },
    ]);
  });

  it("формат Aiken (латиница, ANSWER)", () => {
    const [q] = summary(`What is 2+2?
A. 3
B. 4
C. 5
ANSWER: B`);
    expect(q.options).toEqual(["3", "*4", "5"]);
  });

  it("отметка после маркера и номер ответа цифрой", () => {
    expect(summary(`Вопрос
1) раз
2) *два
3) три`)[0].options).toEqual(["раз", "*два", "три"]);
    expect(summary(`Вопрос
раз
два
Ответ: 2`)[0].options).toEqual(["раз", "*два"]);
  });

  it("многострочный текст вопроса, если варианты помечены", () => {
    const [q] = summary(`Прочитайте текст.
Сколько в нём предложений?
- одно
- *два`);
    expect(q.text).toBe("Прочитайте текст.\nСколько в нём предложений?");
    expect(q.options).toEqual(["одно", "*два"]);
  });

  it("сплошной текст без пустых строк делится по нумерации 1. 2. 3.", () => {
    const qs = summary(`1. Первый?
*да
нет
2. Второй?
да
*нет
3. Третий?
*а
б`);
    expect(qs.map((q) => q.text)).toEqual(["Первый?", "Второй?", "Третий?"]);
    expect(qs[1].options).toEqual(["да", "*нет"]);
  });

  it("предупреждения: нет правильного, мало вариантов, неизвестная буква в ответе", () => {
    const [a, b] = summary(`Без ответа?
да
нет

Один вариант?
*да
Ответ: я`);
    expect(a.warnings).toEqual(["Не отмечен правильный ответ"]);
    expect(b.warnings).toContain("Меньше двух вариантов ответа");
    expect(b.warnings).toContain("В строке «Ответ» не найден вариант «я»");
  });

  it("Windows-переводы строк и лишние пробелы", () => {
    const [q] = summary("  Вопрос?  \r\n  *да \r\n нет \r\n\r\n");
    expect(q).toMatchObject({ text: "Вопрос?", options: ["*да", "нет"] });
  });

  it("пустой текст — нет вопросов", () => {
    expect(parseQuickInput("  \n\n ")).toEqual([]);
  });

  it("краткий ответ: строка «Ответ» без вариантов", () => {
    const [p] = parseQuickInput(`Сколько будет 1/4 + 1/4?
Ответ: 0,5; 1/2`);
    expect(p.question.type).toBe("short");
    expect(p.question.data).toEqual({ answers: ["0,5", "1/2"], numeric: true, tolerance: null });
    expect(p.warnings).toEqual([]);
  });

  it("краткий ответ словом", () => {
    const [p] = parseQuickInput(`Столица Франции?
Ответ: Париж`);
    expect(p.question.data).toEqual({ answers: ["Париж"], numeric: false, tolerance: null });
  });

  it("верно / неверно", () => {
    const [p] = parseQuickInput(`1/2 больше 1/3
*Верно
Неверно`);
    expect(p.question.type).toBe("truefalse");
    expect(p.question.options.map((o) => [o.text, o.correct])).toEqual([["Верно", true], ["Неверно", false]]);
    const [q] = parseQuickInput(`1/2 меньше 1/3
Верно
Неверно
Ответ: неверно`);
    expect(q.question.options.map((o) => o.correct)).toEqual([false, true]);
    expect(q.warnings).toEqual([]);
  });

  it("формулы $…$ сохраняются как есть", () => {
    const [p] = parseQuickInput(`Чему равно $\\frac{1}{2}+\\frac{1}{4}$?
*$\\frac{3}{4}$
$\\frac{2}{6}$`);
    expect(p.question.text).toBe("Чему равно $\\frac{1}{2}+\\frac{1}{4}$?");
    expect(p.question.options.map((o) => o.text)).toEqual(["$\\frac{3}{4}$", "$\\frac{2}{6}$"]);
  });

  it("соответствие через «=»", () => {
    const [p] = parseQuickInput(`Сопоставьте столицы
Франция = Париж
Италия = Рим
= Лондон`);
    expect(p.question.type).toBe("matching");
    expect(matchingData(p.question).pairs.map((x) => [x.left, x.right])).toEqual([["Франция", "Париж"], ["Италия", "Рим"]]);
    expect(matchingData(p.question).extras.map((x) => x.text)).toEqual(["Лондон"]);
    expect(p.warnings).toEqual([]);
  });

  it("пропуски [[…]]", () => {
    const [p] = parseQuickInput(`Столица Франции — [[Париж|Paris]], а 2 + 2 = [[*4|5|22]].`);
    const d = clozeData(p.question);
    expect(p.question.type).toBe("cloze");
    expect(d.gaps.map((g) => [g.kind, g.answers, g.options.map((o) => o.text)])).toEqual([
      ["input", ["Париж", "Paris"], []],
      ["select", [], ["4", "5", "22"]],
    ]);
    expect(d.gaps[1].correct).toBe(d.gaps[1].options[0].id);
    expect(d.passage).toMatch(/^Столица Франции — \{\{[\w-]+\}\}, а 2 \+ 2 = \{\{[\w-]+\}\}\.$/);
    expect(p.question.text).toBe("Вставьте пропущенные слова");
  });

  it("пропуски: задание отдельной строкой", () => {
    const [p] = parseQuickInput(`Вставьте слово
Река [[Волга]] впадает в [[Каспийское]] море.`);
    expect(p.question.text).toBe("Вставьте слово");
    expect(clozeData(p.question).gaps).toHaveLength(2);
  });

  it("развёрнутый ответ", () => {
    const [p] = parseQuickInput(`Опишите свой день (3 балла)
Ответ: развёрнутый`);
    expect(p.question.type).toBe("essay");
    expect(p.question.points).toBe(3);
    expect(p.warnings).toEqual([]);
  });
});
