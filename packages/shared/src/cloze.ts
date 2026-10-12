// Текст с пропусками: «Столица — {{g1}}». Метка пропуска — только вне формул $…$.
import { joinMath, splitMath, type MathSegment } from "./math";

export type PassagePart = MathSegment | { kind: "gap"; id: string };

/** Текст с формулами и пропусками {{id}} (пропуски — только вне формул). */
export function splitPassage(s: string): PassagePart[] {
  const out: PassagePart[] = [];
  for (const p of splitMath(s)) {
    if (p.kind === "math") {
      out.push(p);
      continue;
    }
    // Цикл exec вместо matchAll: сайт ученика собирается под ES2019.
    const re = /\{\{([A-Za-z0-9_-]+)\}\}/g;
    let last = 0;
    let m: RegExpExecArray | null;
    while ((m = re.exec(p.value))) {
      if (m.index > last) out.push({ kind: "text", value: p.value.slice(last, m.index) });
      out.push({ kind: "gap", id: m[1] });
      last = m.index + m[0].length;
    }
    if (last < p.value.length) out.push({ kind: "text", value: p.value.slice(last) });
  }
  return out;
}

export const joinPassage = (parts: PassagePart[]) =>
  parts.map((p) => (p.kind === "gap" ? `{{${p.id}}}` : joinMath([p]))).join("");

/** Id пропусков в порядке появления в тексте. */
export const passageGapIds = (s: string) => splitPassage(s).flatMap((p) => (p.kind === "gap" ? [p.id] : []));
