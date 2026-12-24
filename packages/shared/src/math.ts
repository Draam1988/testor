// Формулы внутри текста теста: «Найдите $\frac{1}{2}$». Литеральный доллар — «\$».

export type MathSegment = { kind: "text"; value: string } | { kind: "math"; value: string };

/** Есть ли в строке формула для показа: явная $…$, простая дробь 2/3 или степень a^2 без $…$. */
export const hasMath = (s: string) => splitMathWithFractions(s).some((p) => p.kind === "math");

/** Степень без $…$: a^2, x^{10}, (a+b)^2 — без пробелов вокруг ^. */
const POWER = /[0-9A-Za-zα-ωΑ-Ω)]\^(?:\{(?:[^{}]|\{[^{}]*\})*\}|[0-9A-Za-zα-ωΑ-Ω])/;
/** Простая числовая дробь: 3/4, «10 / 15». */
const FRACTION = /(\d+)\s*\/\s*(\d+)/;
/** Знаки куска формулы вокруг степени — до слова, знака препинания или уже показанной формулы. */
const IN_FORMULA = /[0-9A-Za-zα-ωΑ-Ω+\-−*·×÷=<>≈≠≤≥()\[\]{}.,_|^]/;
/** Край куска: пробел, знак препинания или висящая операция («2^3,», «a^2 +») — остаются текстом. */
const AT_EDGE = /[\s,.;:+\-−*·×÷=<>]/;
const BRACKETS: [string, string][] = [["(", ")"], ["[", "]"], ["{", "}"]];

/** Поиск формул без $…$ замедляется как квадрат длины: на 100 000 знаков окно замерло бы на минуту. */
const MAX_PLAIN = 5000;

/** Разбивает текст и явные формулы; обычная запись — дробь 3/4, степень a^2 — тоже становится формулой. Исходный текст не меняется. */
export function splitMathWithFractions(s: string): MathSegment[] {
  if (s.length > MAX_PLAIN) return splitMath(s);
  return splitMath(s).flatMap((part) => (part.kind === "math" ? [part] : plainFormulas(part.value)));
}

function plainFormulas(text: string): MathSegment[] {
  const out: MathSegment[] = [];
  const words = (value: string) => value && out.push({ kind: "text", value });
  let end = 0;
  // Что встретится раньше — дробь или степень: «a^2/2» начинается со степени, «1/2 + 2^3» — с дроби.
  for (let at = 0; at < text.length; ) {
    const rest = text.slice(at);
    const fraction = rest.search(FRACTION);
    const power = rest.search(POWER);
    if (fraction < 0 && power < 0) break;
    if (fraction >= 0 && (power < 0 || fraction <= power)) {
      const m = FRACTION.exec(rest)!;
      words(text.slice(end, at + fraction));
      out.push({ kind: "math", value: `\\frac{${m[1]}}{${m[2]}}` });
      end = at + fraction + m[0].length;
      at = end;
    } else {
      const from = at + power;
      // Степень: формула — вся запись вокруг неё, «a^2-2ab+b^2», а не только «a^2».
      const span = formulaSpan(text, from, from + POWER.exec(rest)![0].length, end);
      if (!span) {
        at = from + 1;
        continue;
      }
      words(text.slice(end, span[0]));
      out.push({ kind: "math", value: text.slice(span[0], span[1]) });
      end = at = span[1];
    }
  }
  words(text.slice(end));
  return out.length ? out : [{ kind: "text", value: text }];
}

/** Кусок формулы вокруг степени [от, до) или null, если после обрезки краёв степени не осталось. */
function formulaSpan(text: string, start: number, end: number, min: number): [number, number] | null {
  let from = start;
  let to = end;
  const fits = (c: string) => c !== "\n" && (IN_FORMULA.test(c) || c.trim() === "");
  while (from > min && fits(text[from - 1])) from--;
  while (to < text.length && fits(text[to])) to++;
  // Сразу за куском дробь («2^3 + 1/2»): её числитель — ещё не формула степени.
  const shorter = text.slice(from, to).replace(/\s*[0-9]+(?:[.,][0-9]+)?\s*[+\-−·×=*/<>]?\s*$/, "");
  if (/^\s*\/\s*\d/.test(text.slice(to)) && POWER.test(shorter)) to = from + shorter.length;
  let a = from;
  let b = to;
  for (let cut = true; cut; ) {
    cut = false;
    while (a < b && AT_EDGE.test(text[a])) {
      a++;
      cut = true;
    }
    while (b > a && AT_EDGE.test(text[b - 1])) {
      b--;
      cut = true;
    }
    // Непарные скобки по краям — текст: «равно (a+b)^2)».
    for (const [open, close] of BRACKETS) {
      const piece = text.slice(a, b);
      const count = (c: string) => piece.split(c).length - 1;
      if (b > a && text[b - 1] === close && count(close) > count(open)) {
        b--;
        cut = true;
      }
      if (a < b && text[a] === open && count(open) > count(close)) {
        a++;
        cut = true;
      }
    }
  }
  const run = text.slice(a, b);
  // Непарные фигурные скобки сломали бы формулу — остаётся текстом.
  return POWER.test(run) && run.split("{").length === run.split("}").length ? [a, b] : null;
}

export function splitMath(s: string): MathSegment[] {
  const out: MathSegment[] = [];
  let text = "";
  let i = 0;
  while (i < s.length) {
    const c = s[i];
    if (c === "\\" && s[i + 1] === "$") {
      text += "$";
      i += 2;
      continue;
    }
    if (c === "$") {
      const end = findClosing(s, i + 1);
      if (end >= 0) {
        if (text) out.push({ kind: "text", value: text });
        text = "";
        const latex = s.slice(i + 1, end);
        if (latex.trim()) out.push({ kind: "math", value: latex });
        i = end + 1;
        continue;
      }
    }
    text += c;
    i++;
  }
  if (text) out.push({ kind: "text", value: text });
  return out;
}

/** Закрывающий «$» (не экранированный) или −1. */
function findClosing(s: string, from: number): number {
  for (let i = from; i < s.length; i++) {
    if (s[i] === "\\") i++;
    else if (s[i] === "$") return i;
  }
  return -1;
}

export const joinMath = (parts: MathSegment[]) =>
  parts.map((p) => (p.kind === "math" ? `$${p.value}$` : p.value.replace(/\$/g, "\\$"))).join("");

/** Текст без разметки — для списков, заголовков окон и подсказок: \frac{a}{b} → (a)/(b). */
const SUPER: Record<string, string> = { "0": "⁰", "1": "¹", "2": "²", "3": "³", "4": "⁴", "5": "⁵", "6": "⁶", "7": "⁷", "8": "⁸", "9": "⁹", "+": "⁺", "-": "⁻", "−": "⁻", "=": "⁼", "(": "⁽", ")": "⁾", n: "ⁿ" };
const SUB: Record<string, string> = { "0": "₀", "1": "₁", "2": "₂", "3": "₃", "4": "₄", "5": "₅", "6": "₆", "7": "₇", "8": "₈", "9": "₉", "+": "₊", "-": "₋", "−": "₋", "=": "₌", "(": "₍", ")": "₎", n: "ₙ" };
const SUPERSCRIPT = /\^(\{[^{}]*\}|[0-9A-Za-z])/g;
const SUBSCRIPT = /_(\{[^{}]*\}|[0-9A-Za-z])/g;

/** x^{10} → x¹⁰, a_n → aₙ — если все знаки показателя есть в Юникоде, иначе как было. */
function scripts(s: string, re: RegExp, table: Record<string, string>): string {
  return s.replace(re, (whole: string, body: string) => {
    const chars = [...body.replace(/^\{|\}$/g, "")];
    return chars.every((c) => table[c]) ? chars.map((c) => table[c]).join("") : whole;
  });
}

/** Текст без разметки — для списков, заголовков окон и подсказок: \frac{a}{b} → (a)/(b), x^{2} → x². */
export function mathToPlain(s: string): string {
  return splitMath(s)
    .map((p) =>
      p.kind === "text"
        ? scripts(p.value, SUPERSCRIPT, SUPER)
        : scripts(scripts(p.value, SUPERSCRIPT, SUPER), SUBSCRIPT, SUB)
            .replace(/\\[dt]?frac\{([^{}]*)\}\{([^{}]*)\}/g, "($1)/($2)")
            .replace(/\\sqrt\{([^{}]*)\}/g, "√($1)")
            .replace(/\\(times|cdot)/g, "·")
            .replace(/\\div/g, ":")
            .replace(/\\(le|leq)/g, "≤")
            .replace(/\\(ge|geq)/g, "≥")
            .replace(/\\(ne|neq)/g, "≠")
            .replace(/\\pi/g, "π")
            .replace(/\\left|\\right|[{}]/g, "")
            .replace(/\\,|\\ /g, " ")
            .trim(),
    )
    .join("");
}
