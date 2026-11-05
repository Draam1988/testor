// Формулы внутри текста теста: «Найдите $\frac{1}{2}$». Литеральный доллар — «\$».

export type MathSegment = { kind: "text"; value: string } | { kind: "math"; value: string };

/** Есть ли в строке явная формула или простая дробь вида 2/3. */
export const hasMath = (s: string) => splitMathWithFractions(s).some((p) => p.kind === "math");

/** Разбивает текст и явные формулы, превращая обычные числовые дроби в формулы для показа. */
export function splitMathWithFractions(s: string): MathSegment[] {
  return splitMath(s).flatMap((part) => {
    if (part.kind === "math") return [part];
    const out: MathSegment[] = [];
    const fraction = /(\d+)\s*\/\s*(\d+)/g;
    let end = 0;
    for (const match of part.value.matchAll(fraction)) {
      const index = match.index ?? 0;
      if (index > end) out.push({ kind: "text", value: part.value.slice(end, index) });
      out.push({ kind: "math", value: `\\frac{${match[1]}}{${match[2]}}` });
      end = index + match[0].length;
    }
    if (end < part.value.length) out.push({ kind: "text", value: part.value.slice(end) });
    return out.length ? out : [part];
  });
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
export function mathToPlain(s: string): string {
  return splitMath(s)
    .map((p) =>
      p.kind === "text"
        ? p.value
        : p.value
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
