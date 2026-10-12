import { describe, expect, it } from "vitest";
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
});
