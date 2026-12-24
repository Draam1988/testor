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
 * Убирает номер вопроса в начале: «1.», «1)», «1: Текст», «Вопрос 1.», «№1».
 * Начало примера номером не считается («12:4 = ?», «0.5 + 0.5 = ?»); если не ясно — текст
 * остаётся целиком и добавляется замечание.
 */
function stripNumber(text: string, warnings: string[]): string {
  const sure = /^\s*(?:(?:вопрос\s*|№\s*)\d+\s*[.):]|\d+\s*\))\s*/i.exec(text);
  if (sure) return text.slice(sure[0].length);

  const dot = /^\s*(\d+)(\s*)\.(\s*)/.exec(text);
  if (dot && Number(dot[1]) > 0) {
    const rest = text.slice(dot[0].length);
    if (dot[3] || !/^(\d|\(\d)/.test(rest)) return rest;
    warnings.push(`Число «${text.trim().split(/\s/)[0]}» в начале оставлено. Если «${dot[1]}.» — номер вопроса, поставьте после него пробел`);
    return text;
  }

  // Двоеточие — ещё и знак деления: «12:4», «12 : 4», «12: x = 4».
  const colon = /^\s*(\d+):(\s*)/.exec(text);
  if (colon) {
    const rest = text.slice(colon[0].length);
    // Номер — только перед словами: «3: В каком году», но не «15: a + 3».
    if (colon[1].length <= 3 && (colon[2] || /^[«"]?[a-zа-яё]{3,}/i.test(rest)) && /^[«"]?(?:[a-zа-яё]\s+)?[a-zа-яё]{2,}/i.test(rest) && !rest.includes("=")) return rest;
    if (colon[2] || !/^\d/.test(rest)) {
      warnings.push(`«${colon[1]}:» в начале оставлено: похоже на деление. Если это номер вопроса, напишите «${colon[1]}.»`);
    }
  }
  return text;
}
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

  let questionText = lines.slice(0, firstOption).join("\n");
  questionText = stripNumber(questionText, warnings);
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
    return { question: essay, warnings };
  }

  // Только текст вопроса и строка «Ответ» — краткий ответ.
  if (lines.length === 1 && answerSpec !== null) {
    const answers = (answerSpec as string).split(";").map((a) => a.trim()).filter(Boolean);
    const short = { ...newQuestion("short"), id: q.id, text: q.text, points: q.points };
    short.data = { answers, numeric: answers.length > 0 && answers.every(looksNumeric), tolerance: null };
    if (!answers.length) warnings.push("Не указан верный ответ");
    return { question: short, warnings };
  }

  const optionLines = lines.slice(firstOption);
  // «+3» — отметка или число со знаком? Число, если верный ответ отмечен иначе или рядом другие числа со знаком.
  // Плюс перед меткой варианта («+2) Париж») — всегда отметка.
  const markBeforeLabel = (l: string) => CORRECT_MARK.test(l) && hasMarker(l);
  const bare = optionLines.map((l) => (markBeforeLabel(l) ? l.replace(CORRECT_MARK, "") : l).replace(OPTION_MARKER, ""));
  const plusIsSign =
    answerSpec !== null ||
    optionLines.some((l) => l.startsWith("*")) ||
    bare.some((l) => l.startsWith("*") || /^[-−–]\d/.test(l)) ||
    bare.every((l) => /^\+\d/.test(l));

  const optionKeys: string[] = [];
  q.options = optionLines.map((line) => {
    let rest = line;
    let correct = false;
    const takeMark = () => {
      if (!CORRECT_MARK.test(rest)) return;
      if (/^\+\d/.test(rest) && !markBeforeLabel(rest)) {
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
  const hasExtra = lefts.length < q.options.length;
  const sameLeft = lefts.length > 1 && lefts.every((l) => l === lefts[0]);
  const marked = q.options.filter((o) => o.correct).length;
  // Отмечены все строки с разными левыми частями — отметки лишние, это пары.
  const allPairsMarked = marked === q.options.length && !sameLeft;
  const isChoice = answerSpec !== null || (marked > 0 && !allPairsMarked) || (sameLeft && !hasExtra);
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
      if (marked) warnings.push("Отмечены все строки со знаком «=», поэтому это соответствие. Для выбора ответа перепишите варианты без « = »");
    return { question: m, warnings };
    }
  }

  if (marked > 0 && !allPairsMarked && !sameLeft && q.options.every((o) => o.text.startsWith("= ") || o.text.includes(" = "))) {
    warnings.push("Есть отметка верного, поэтому это выбор ответа. Для соответствия уберите отметки");
  }

  // «Верно» / «Неверно» — вопрос «верно / неверно»; «Ответ: верно» отмечает вариант по тексту.
  const isTrueFalse =
    q.options.length === 2 && q.options.map((o) => o.text.trim().toLowerCase()).join("|") === "верно|неверно";
  if (isTrueFalse) {
    q.type = "truefalse";
    const spec = (answerSpec as string | null)?.trim().toLowerCase();
    if (spec === "верно" || spec === "неверно") {
      const marked = q.options.find((o) => o.correct)?.text.trim().toLowerCase();
      if (marked && marked !== spec) warnings.push(`Отмечено «${marked}», а в строке «Ответ» — «${spec}»: взято из строки. Проверьте`);
      q.options.forEach((o) => (o.correct = o.text.trim().toLowerCase() === spec));
      answerSpec = null;
    }
  }

  const before = q.options.filter((o) => o.correct);
  if (answerSpec !== null) {
    q.options.forEach((o) => (o.correct = false));
    applyAnswerSpec(q, optionKeys, answerSpec, warnings);
    if (before.some((o) => !o.correct) || (before.length && q.options.some((o) => o.correct && !before.includes(o)))) {
      warnings.push("Отметка у варианта и строка «Ответ» указывают на разное: верными стали все. Проверьте");
    }
    before.forEach((o) => (o.correct = true));
  }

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
  const warnings: string[] = [];
  const task = taskFirst ? stripNumber(lines[0], warnings).trim() : CLOZE_TASK;
  let body = (taskFirst ? lines.slice(1) : lines).join("\n");
  if (!taskFirst) body = stripNumber(body, warnings);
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
  if (!gaps.length) warnings.push("Нет ни одного пропуска");
  return { question: q, warnings };
}

/** «а, в» / «1 3» / «B» / «Париж» → отметить соответствующие варианты правильными. */
function applyAnswerSpec(q: Question, keys: string[], spec: string, warnings: string[]) {
  const mark = (list: number[]) => list.forEach((i) => (q.options[i].correct = true));
  const clean = (s: string) => s.trim().replace(/\s+/g, " ").replace(/\.$/, "");
  /** Вариант с таким текстом. Регистр важен («Аа» и «аа»), если без него подходит не один. */
  const byText = (s: string) => {
    const exact = q.options.findIndex((o) => clean(o.text) === clean(s));
    if (exact >= 0) return exact;
    const similar = q.options.map((o, i) => (clean(o.text).toLowerCase() === clean(s).toLowerCase() ? i : -1)).filter((i) => i >= 0);
    return similar.length === 1 ? similar[0] : -1;
  };
  const byPosition = (token: string) => {
    const t = token.toLowerCase();
    let index = -1;
    if (/^\d+$/.test(t)) index = Number(t) - 1;
    else if (t.length === 1 && RU_LETTERS.includes(t)) index = RU_LETTERS.indexOf(t);
    else if (t.length === 1 && EN_LETTERS.includes(t)) index = EN_LETTERS.indexOf(t);
    return index < q.options.length ? index : -1;
  };
  const same = (a: number[], b: number[]) => a.length === b.length && a.every((i) => b.includes(i));
  const list = (indexes: number[]) => indexes.map((i) => `«${q.options[i].text}»`).join(", ");

  const raw = spec.split(/[\s,;]+/).filter((t) => t.replace(/[.)]$/, ""));
  const tokens = raw.map((t) => t.replace(/[.)]$/, ""));
  if (!tokens.length) return;
  // «2)» — точно метка или номер, а не текст варианта.
  const sureLabel = raw.every((t) => t.endsWith(")"));
  // Ответ, записанный текстом вариантов: целиком, через «;», через запятую или пробел.
  const texts = [[spec], spec.split(";"), spec.split(/[,;]/), tokens]
    .map((parts) => parts.filter((p) => p.trim()).map(byText))
    .find((found) => found.length > 0 && found.every((i) => i >= 0));

  const labels = tokens.map((t) => keys.indexOf(t.toLowerCase()));
  if (labels.every((i) => i >= 0)) {
    mark(labels);
    if (texts && !sureLabel && !same(texts, labels)) warnings.push(`«Ответ: ${spec.trim()}» принят за метку варианта: отмечено ${list(labels)}. Проверьте`);
    return;
  }
  const positions = tokens.map((t, k) => (labels[k] >= 0 ? labels[k] : byPosition(t)));
  const allPositions = positions.every((i) => i >= 0);
  if (texts && !(sureLabel && allPositions)) {
    mark(texts);
    if (allPositions && !same(texts, positions)) {
      warnings.push(`«Ответ: ${spec.trim()}» принят за текст варианта, а не за номер: отмечено ${list(texts)}. Проверьте`);
    }
    return;
  }
  if (allPositions) {
    mark(positions);
    if (tokens.some((t, k) => byText(t) >= 0 && byText(t) !== positions[k])) {
      warnings.push(`«Ответ: ${spec.trim()}» принят за номера вариантов: отмечено ${list(positions)}. Проверьте`);
    }
    return;
  }
  if (new Set(tokens.map((t, k) => (labels[k] >= 0 ? "метка" : byText(t) >= 0 ? "текст" : positions[k] >= 0 ? "номер" : ""))).size > 1) {
    warnings.push(`В строке «Ответ: ${spec.trim()}» смешаны номера и тексты вариантов. Проверьте отметки`);
  }
  tokens.forEach((token, k) => {
    const index = [labels[k], byText(token), positions[k]].find((i) => i >= 0);
    if (index !== undefined) mark([index]);
    else warnings.push(`В строке «Ответ» не найден вариант «${token}»`);
  });
}
