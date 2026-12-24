// Быстрый ввод: разбор вопросов из обычного текста.
//
// Формат (нестрогий, рассчитан на текст из Word и методичек):
//
//   1. Чему равно 1/2 + 1/4?          ← вопрос; номер «1.» / «1)» необязателен
//   *3/4                              ← * или + в начале — правильный ответ
//   2/6
//   1/6
//                                     ← пустая строка — следующий вопрос
//   2. Какие дроби равны 1/2? (2 балла)
//   а) 2/4                            ← варианты можно пометить а) б) / a) b) / 1) 2) / - •
//   б) 3/5
//   в) 5/10
//   Ответ: а, в                       ← или так: буквы/номера правильных вариантов
//
//   3. Сколько будет 1/4 + 1/4?       ← без вариантов, но со строкой «Ответ» — краткий ответ
//   Ответ: 0,5; 1/2                   ← допустимые записи через «;» (запятая — десятичный знак)
//
//   5. Сопоставьте столицы            ← все строки вида «слева = справа» — соответствие
//   Франция = Париж
//   Италия = Рим
//   = Лондон                          ← строка «= …» — лишний вариант справа
//
//   6. Столица — [[Париж|Paris]], а 2+2 = [[*4|5|22]].   ← [[…]] — пропуски: ввод или (со *) выбор
//
//   4. 1/2 больше 1/3                 ← варианты «Верно» / «Неверно» — вопрос «верно / неверно»
//   *Верно
//   Неверно
//
// Несколько правильных → вопрос «несколько ответов».

import type { Question } from "@testor/shared";
import { CLOZE_TASK, looksNumeric, newGap, newOption, newPair, newPartItem, newQuestion } from "./model";

export interface ParsedQuestion {
  question: Question;
  warnings: string[];
}

const RU_LETTERS = "абвгдежзиклмнопрстуфхцчшщэюя";
const EN_LETTERS = "abcdefghijklmnopqrstuvwxyz";

/**
 * Номер вопроса в начале строки: «1.», «1)», «1: », «Вопрос 1.», «№1».
 * Начало примера номером не считается: «12:4 = ?», «0.5 + 0.5 = ?», «0.(3) = ?».
 */
const QUESTION_NUM = /^\s*(?:(?:вопрос\s*|№\s*)\d+\s*[.):]\s*|[1-9]\d*(?:\s*\)|\s*\.(?![\d(])|:(?=\s+[^\s\d]))\s*)/i;
/** Отметка правильного ответа. */
const CORRECT_MARK = /^[*+]\s*/;
/** Маркер варианта: «а)», «a.», «1)», «-», «•», «–». */
const OPTION_MARKER = /^(?:([a-zа-яё])[.)]|(\d+)\)|[-–•])\s+/i;
/** Строка с ответами: «Ответ: а, в», «Ответы: 1 3», «ANSWER: B». */
const ANSWER_LINE = /^\s*(?:ответы?|правильн\S*\s+ответы?|answer)\s*[:\-–]\s*(.+)$/i;
/** Баллы в конце вопроса: «(2 балла)», «(1 б.)», «[2]». */
const POINTS = /\s*(?:\((\d+(?:[.,]\d+)?)\s*(?:балл\S*|б\.?)\)|\[(\d+(?:[.,]\d+)?)\])\s*$/i;

export function parseQuickInput(text: string): ParsedQuestion[] {
  return splitBlocks(text)
    .map(parseBlock)
    .filter((p): p is ParsedQuestion => p !== null);
}

/**
 * Делит текст на вопросы. Основной разделитель — пустая строка.
 * Если пустых строк нет вовсе, новый вопрос начинается со строки «N. …»,
 * где N — следующий по порядку номер.
 */
function splitBlocks(text: string): string[][] {
  const lines = text.replace(/\r\n?/g, "\n").split("\n");
  const blocks: string[][] = [];
  let current: string[] = [];
  for (const line of lines) {
    if (line.trim() === "") {
      if (current.length) blocks.push(current);
      current = [];
    } else {
      current.push(line);
    }
  }
  if (current.length) blocks.push(current);

  if (blocks.length !== 1) return blocks;

  // Сплошной текст без пустых строк: режем по последовательной нумерации «1.», «2.», …
  const result: string[][] = [];
  let expected = 1;
  for (const line of blocks[0]) {
    const m = /^\s*(\d+)\.\s+/.exec(line);
    if (m && Number(m[1]) === expected) {
      result.push([line]);
      expected++;
    } else if (result.length) {
      result[result.length - 1].push(line);
    } else {
      result.push([line]);
    }
  }
  return result;
}

function parseBlock(rawLines: string[]): ParsedQuestion | null {
  const warnings: string[] = [];
  let lines = rawLines.map((l) => l.trim());

  // Строка «Ответ: …» — отдельно.
  let answerSpec: string | null = null;
  lines = lines.filter((l) => {
    const m = ANSWER_LINE.exec(l);
    if (m) answerSpec = m[1];
    return !m;
  });
  if (!lines.length) return null;

  // [[…]] в тексте — пропуски.
  if (lines.some((l) => l.includes("[["))) return parseCloze(lines);

  // Где начинаются варианты: первая строка с маркером «а)», «-», «1)» (кроме первой строки) —
  // тогда текст вопроса может занимать несколько строк. Без маркеров — со второй строки.
  const hasMarker = (l: string) => OPTION_MARKER.test(l.replace(CORRECT_MARK, ""));
  let firstOption = lines.findIndex((l, i) => i > 0 && hasMarker(l));
  if (firstOption === -1) firstOption = 1;

  let questionText = lines.slice(0, firstOption).join("\n").replace(QUESTION_NUM, "");
  const q = newQuestion();

  const pts = POINTS.exec(questionText);
  if (pts) {
    q.points = Number((pts[1] ?? pts[2]).replace(",", "."));
    questionText = questionText.slice(0, pts.index);
  }
  q.text = questionText.trim();

  // «Ответ: развёрнутый» без вариантов — развёрнутый ответ.
  if (lines.length === 1 && (answerSpec as string | null)?.trim().toLowerCase().startsWith("развёрнут")) {
    const essay = { ...newQuestion("essay"), id: q.id, text: q.text, points: q.points };
    return { question: essay, warnings: [] };
  }

  // Только текст вопроса и строка «Ответ» — краткий ответ.
  if (lines.length === 1 && answerSpec !== null) {
    const answers = (answerSpec as string).split(";").map((a) => a.trim()).filter(Boolean);
    const short = { ...newQuestion("short"), id: q.id, text: q.text, points: q.points };
    short.data = { answers, numeric: answers.length > 0 && answers.every(looksNumeric), tolerance: null };
    return { question: short, warnings: answers.length ? [] : ["Не указан верный ответ"] };
  }

  const optionLines = lines.slice(firstOption);
  // «+3» — отметка или число со знаком? Число, если верный ответ отмечен иначе или рядом другие числа со знаком.
  const bare = optionLines.map((l) => l.replace(OPTION_MARKER, ""));
  const plusIsSign =
    answerSpec !== null || bare.some((l) => l.startsWith("*") || /^[-−–]\d/.test(l)) || bare.every((l) => /^\+\d/.test(l));

  const optionKeys: string[] = [];
  q.options = optionLines.map((line) => {
    let rest = line;
    let correct = false;
    const takeMark = () => {
      if (!CORRECT_MARK.test(rest)) return;
      if (/^\+\d/.test(rest)) {
        if (plusIsSign) return;
        warnings.push(`«${rest}»: плюс принят за отметку верного ответа. Если это число со знаком, отметьте верный ответ звёздочкой`);
      }
      correct = true;
      rest = rest.replace(CORRECT_MARK, "");
    };
    takeMark();
    const m = OPTION_MARKER.exec(rest);
    let key = "";
    if (m) {
      key = (m[1] ?? m[2] ?? "").toLowerCase();
      rest = rest.slice(m[0].length);
    }
    // Отметка может стоять и после маркера: «а) *3/4».
    takeMark();
    optionKeys.push(key);
    return { ...newOption(), text: rest.trim(), correct };
  });

  // Все строки «слева = справа» — соответствие; «= текст» — лишний вариант справа.
  // Отмечен верный или слева везде одно и то же («x = 1», «x = 2») — это выбор ответа.
  const lefts = q.options.filter((o) => !o.text.startsWith("= ")).map((o) => o.text.split(" = ")[0].trim());
  const isChoice = answerSpec !== null || q.options.some((o) => o.correct) || (lefts.length > 1 && lefts.every((l) => l === lefts[0]));
  if (!isChoice && q.options.length >= 2 && q.options.every((o) => o.text.startsWith("= ") || o.text.includes(" = "))) {
    const pairs = [];
    const extras = [];
    for (const o of q.options) {
      if (o.text.startsWith("= ")) extras.push({ ...newPartItem(), text: o.text.slice(2).trim() });
      else {
        const at = o.text.indexOf(" = ");
        pairs.push({ ...newPair(), left: o.text.slice(0, at).trim(), right: o.text.slice(at + 3).trim() });
      }
    }
    if (pairs.length >= 2) {
      const m = { ...newQuestion("matching"), id: q.id, text: q.text, points: q.points };
      m.data = { pairs, extras };
      return { question: m, warnings: [] };
    }
  }

  // «Верно» / «Неверно» — вопрос «верно / неверно»; «Ответ: верно» отмечает вариант по тексту.
  const isTrueFalse =
    q.options.length === 2 && q.options.map((o) => o.text.trim().toLowerCase()).join("|") === "верно|неверно";
  if (isTrueFalse) {
    q.type = "truefalse";
    const spec = (answerSpec as string | null)?.trim().toLowerCase();
    if (spec === "верно" || spec === "неверно") {
      q.options.forEach((o) => (o.correct = o.text.trim().toLowerCase() === spec));
      answerSpec = null;
    }
  }

  if (answerSpec !== null) applyAnswerSpec(q, optionKeys, answerSpec, warnings);

  const correctCount = q.options.filter((o) => o.correct).length;
  if (correctCount > 1 && q.type === "single") q.type = "multiple";
  if (q.options.length < 2) warnings.push("Меньше двух вариантов ответа");
  if (correctCount === 0) warnings.push("Не отмечен правильный ответ");
  if (!q.text) warnings.push("Нет текста вопроса");

  return { question: q, warnings };
}

/** Блок с пропусками: задание — первая строка без [[…]] (иначе стандартное), остальное — текст. */
function parseCloze(lines: string[]): ParsedQuestion {
  const taskFirst = !lines[0].includes("[[");
  const task = taskFirst ? lines[0].replace(QUESTION_NUM, "").trim() : CLOZE_TASK;
  let body = (taskFirst ? lines.slice(1) : lines).join("\n");
  if (!taskFirst) body = body.replace(QUESTION_NUM, "");
  const q = newQuestion("cloze");
  q.text = task || CLOZE_TASK;

  const pts = POINTS.exec(body);
  if (pts) {
    q.points = Number((pts[1] ?? pts[2]).replace(",", "."));
    body = body.slice(0, pts.index);
  }

  const gaps = [];
  const re = /\[\[(.+?)\]\]/g;
  let passage = "";
  let last = 0;
  let m: RegExpExecArray | null;
  while ((m = re.exec(body))) {
    const alts = m[1].split("|").map((a) => a.trim()).filter(Boolean);
    const correctAt = alts.findIndex((a) => a.startsWith("*"));
    let gap;
    if (correctAt >= 0) {
      const options = alts.map((a) => ({ ...newPartItem(), text: a.replace(/^\*\s*/, "") }));
      gap = newGap({ kind: "select", answers: [], options, correct: options[correctAt].id });
    } else {
      gap = newGap({ answers: alts });
    }
    gaps.push(gap);
    passage += body.slice(last, m.index) + `{{${gap.id}}}`;
    last = m.index + m[0].length;
  }
  passage += body.slice(last);
  q.data = { passage: passage.trim(), gaps };
  return { question: q, warnings: gaps.length ? [] : ["Нет ни одного пропуска"] };
}

/** «а, в» / «1 3» / «B» / «Париж» → отметить соответствующие варианты правильными. */
function applyAnswerSpec(q: Question, keys: string[], spec: string, warnings: string[]) {
  const same = (s: string) => s.trim().toLowerCase().replace(/\s+/g, " ").replace(/\.$/, "");
  const byText = (s: string) => q.options.findIndex((o) => same(o.text) === same(s));

  // Ответ записан текстом вариантов: «Париж», «0,5; 1/2». Метка варианта важнее текста.
  const whole = byText(spec) >= 0 ? [spec] : spec.split(";").filter((s) => s.trim());
  if (whole.every((s) => byText(s) >= 0 && !/^[a-zа-яё\d]+$/i.test(s.trim()))) {
    whole.forEach((s) => (q.options[byText(s)].correct = true));
    return;
  }

  const tokens = spec
    .toLowerCase()
    .split(/[\s,;]+/)
    .map((t) => t.replace(/[.)]$/, ""))
    .filter(Boolean);

  for (const token of tokens) {
    let index = keys.indexOf(token);
    if (index === -1) {
      if (/^\d+$/.test(token)) index = Number(token) - 1;
      else if (token.length === 1 && RU_LETTERS.includes(token)) index = RU_LETTERS.indexOf(token);
      else if (token.length === 1 && EN_LETTERS.includes(token)) index = EN_LETTERS.indexOf(token);
      // «Ответ: 4» при вариантах 2, 4, 5, 3 — это «4», а не четвёртый вариант.
      const text = byText(token);
      if (text >= 0) {
        if (index >= 0 && index < q.options.length && index !== text) {
          warnings.push(`«Ответ: ${token}» — отмечен вариант «${q.options[text].text}», а не ${index + 1}-й по счёту. Проверьте`);
        }
        index = text;
      }
    }
    if (index >= 0 && index < q.options.length) q.options[index].correct = true;
    else warnings.push(`В строке «Ответ» не найден вариант «${token}»`);
  }
}
