// Разбор работы картинкой (JPG): рисуется на canvas теми же шрифтами, что на экране.
import { formatScore, hasReviewLines, mathToPlain, reviewLines, splitMathWithFractions, verdict, VERDICT_SIGN, type AttemptReport } from "@testor/shared";
import { assetUrl } from "./api";
import { formatNextGrade } from "./resultNote";

const W = 1080;
const PAD = 72;
const INNER = W - PAD * 2;
const C = {
  bg: "#f3f2f2",
  text: "#201f1d",
  muted: "#7d7979",
  divider: "rgba(32,31,29,0.16)",
  accent: "#7d5411",
  ok: "#5d7a45",
  bad: "#a4473b",
  warn: "#9a6d1f",
};
const HEAD = '"Cormorant Garamond", Georgia, serif';
const BODY = '"Lora", Georgia, serif';
const gradeColor = (g: number) => (g >= 4 ? C.ok : g === 3 ? C.warn : C.bad);

/** Перенос текста по словам в пределах ширины. */
function wrap(ctx: CanvasRenderingContext2D, text: string, width: number): string[] {
  const lines: string[] = [];
  for (const para of text.split("\n")) {
    let line = "";
    for (const word of para.split(/\s+/)) {
      const probe = line ? `${line} ${word}` : word;
      if (ctx.measureText(probe).width > width && line) {
        lines.push(line);
        line = word;
      } else line = probe;
    }
    lines.push(line);
  }
  return lines;
}

// ── Текст с формулами ────────────────────────────────────────────────────

/** Картинки формул: ключ «latex|цвет|размер шрифта». */
type Formulas = Map<string, HTMLImageElement>;
const formulaKey = (latex: string, color: string, px: number) => `${latex}|${color}|${px}`;

/** Токен строки: слово, пробел или формула-картинка. */
interface Tok {
  w: number;
  text?: string;
  img?: HTMLImageElement;
  h?: number;
  /** На сколько картинка уходит ниже базовой линии. */
  depth?: number;
}
interface Line {
  toks: Tok[];
  h: number;
}

/**
 * Раскладка текста с формулами по ширине. Формула не разрывается;
 * если картинки формулы нет — вместо неё текстовая замена.
 */
function layout(
  ctx: CanvasRenderingContext2D,
  text: string,
  font: string,
  px: number,
  color: string,
  maxWidth: number,
  step: number,
  formulas: Formulas,
): Line[] {
  ctx.font = font;
  const lines: Line[] = [];
  let cur: Tok[] = [];
  let width = 0;
  let height = step;
  const flush = () => {
    lines.push({ toks: cur, h: height });
    cur = [];
    width = 0;
    height = step;
  };
  const push = (t: Tok, isSpace = false) => {
    if (!isSpace && width + t.w > maxWidth && cur.some((x) => x.text !== " ")) {
      // пробел в конце строки не нужен
      if (cur.length && cur[cur.length - 1].text === " ") cur.pop();
      flush();
    }
    if (isSpace && !cur.length) return;
    cur.push(t);
    width += t.w;
    if (t.h) height = Math.max(height, t.h + 6);
  };
  for (const seg of splitMathWithFractions(text)) {
    const img = seg.kind === "math" ? formulas.get(formulaKey(seg.value, color, px)) : undefined;
    if (seg.kind === "math" && img) {
      const h = Number(img.dataset.h);
      push({ w: Number(img.dataset.w), img, h, depth: Number(img.dataset.depth) });
      continue;
    }
    const plain = seg.kind === "math" ? mathToPlain(`$${seg.value}$`) : seg.value;
    plain.split("\n").forEach((para, pi) => {
      if (pi) flush();
      para.split(/(\s+)/).forEach((word) => {
        if (!word) return;
        if (/^\s+$/.test(word)) push({ w: ctx.measureText(" ").width, text: " " }, true);
        else push({ w: ctx.measureText(word).width, text: word });
      });
    });
  }
  flush();
  return lines;
}

function drawLine(ctx: CanvasRenderingContext2D, line: Line, x: number, baseline: number, font: string, color: string) {
  ctx.font = font;
  ctx.fillStyle = color;
  ctx.textAlign = "left";
  for (const t of line.toks) {
    if (t.img) ctx.drawImage(t.img, x, baseline + (t.depth ?? 0) - (t.h ?? 0), t.w, t.h ?? 0);
    else if (t.text !== " ") ctx.fillText(t.text ?? "", x, baseline);
    x += t.w;
  }
}

/** Формулы отчёта → картинки нужного цвета и размера. Не вышло — формул нет, будет текст. */
async function loadFormulas(report: AttemptReport): Promise<Formulas> {
  const map: Formulas = new Map();
  const wanted: { latex: string; color: string; px: number }[] = [];
  const add = (text: string, px: number, colors: string[]) => {
    for (const seg of splitMathWithFractions(text)) {
      if (seg.kind === "math") for (const color of colors) wanted.push({ latex: seg.value, color, px });
    }
  };
  for (const q of report.questions) {
    add(q.text, 36, [C.text]);
    for (const o of q.options) add(o.text, 28, [C.ok, C.bad, C.muted]);
    if (hasReviewLines(q.type)) for (const l of reviewLines(q)) add(l.text, 28, [C.ok, C.bad, C.muted]);
  }
  if (!wanted.length) return map;
  try {
    const { latexToSvg } = await import("@testor/math");
    await Promise.all(
      wanted.map(
        ({ latex, color, px }) =>
          new Promise<void>((resolve) => {
            const key = formulaKey(latex, color, px);
            if (map.has(key)) return resolve();
            const svg = latexToSvg(latex);
            const ex = px * 0.5;
            const num = (re: RegExp) => Number(re.exec(svg)?.[1] ?? 0);
            const w = num(/width="([\d.]+)ex"/) * ex;
            const h = num(/height="([\d.]+)ex"/) * ex;
            const depth = -num(/vertical-align:\s*(-?[\d.]+)ex/) * ex;
            if (!w || !h) return resolve();
            const sized = svg
              .replace(/currentColor/g, color)
              .replace(/width="[\d.]+ex"/, `width="${w}px"`)
              .replace(/height="[\d.]+ex"/, `height="${h}px"`);
            const img = new Image();
            img.dataset.w = String(w);
            img.dataset.h = String(h);
            img.dataset.depth = String(depth);
            img.onload = () => {
              map.set(key, img);
              resolve();
            };
            img.onerror = () => resolve();
            img.src = "data:image/svg+xml;charset=utf-8," + encodeURIComponent(sized);
          }),
      ),
    );
  } catch {
    map.clear();
  }
  return map;
}

async function loadImages(report: AttemptReport): Promise<Map<string, ImageBitmap | HTMLImageElement>> {
  const ids = new Set<string>();
  for (const q of report.questions) {
    if (q.imageId) ids.add(q.imageId);
    for (const o of q.options) if (o.imageId) ids.add(o.imageId);
  }
  const map = new Map<string, ImageBitmap | HTMLImageElement>();
  await Promise.all(
    [...ids].map(
      (id) =>
        new Promise<void>((resolve) => {
          const img = new Image();
          img.onload = () => {
            map.set(id, img);
            resolve();
          };
          img.onerror = () => resolve();
          img.src = assetUrl(report.workId, id);
        }),
    ),
  );
  return map;
}

/** Нарисовать разбор. dry = только измерить высоту. Возвращает итоговую высоту. */
function draw(
  ctx: CanvasRenderingContext2D,
  r: AttemptReport,
  images: Map<string, ImageBitmap | HTMLImageElement>,
  formulas: Formulas,
  dry: boolean,
): number {
  let y = PAD;
  const text = (s: string, x: number, font: string, color: string, align: CanvasTextAlign = "left") => {
    if (dry) return;
    ctx.font = font;
    ctx.fillStyle = color;
    ctx.textAlign = align;
    ctx.fillText(s, x, y);
  };
  const rule = (color = C.divider, width = 1) => {
    if (!dry) {
      ctx.fillStyle = color;
      ctx.fillRect(PAD, y, INNER, width);
    }
  };
  const image = (id: string | null, maxW: number, x = PAD) => {
    const img = id ? images.get(id) : undefined;
    if (!img) return;
    const scale = Math.min(1, maxW / img.width, 320 / img.height);
    const w = img.width * scale;
    const h = img.height * scale;
    if (!dry) ctx.drawImage(img, x, y, w, h);
    y += h + 16;
  };

  // Шапка
  y += 20;
  text("ТЕСТОР", PAD, `600 26px ${HEAD}`, C.text);
  text(new Date().toLocaleDateString("ru-RU"), W - PAD, `22px ${BODY}`, C.muted, "right");
  y += 56;
  ctx.font = `600 52px ${HEAD}`;
  for (const line of wrap(ctx, r.title, INNER)) {
    text(line, PAD, `600 52px ${HEAD}`, C.text);
    y += 58;
  }
  text(r.name, PAD, `30px ${BODY}`, C.muted);
  y += 40;
  rule(C.text);
  y += 24;

  // Оценка и итог
  const gradeTop = y;
  y += 150;
  text(String(r.grade), PAD, `400 190px ${HEAD}`, gradeColor(r.grade));
  const statsX = PAD + 190;
  const yy = y;
  y = gradeTop + 70;
  text(`${formatScore(r.score)} из ${formatScore(r.maxScore)} баллов`, statsX, `600 40px ${HEAD}`, C.text);
  y += 50;
  text(`${Math.round(r.percent)}% · верно ${r.right} из ${r.total}`, statsX, `28px ${BODY}`, C.muted);
  // У цифр Cormorant старый стиль: «3», «4», «5» уходят ниже строки — запас под хвост.
  y = yy + 64;
  if (r.nextGrade) {
    text(formatNextGrade(r.nextGrade), PAD, `28px ${BODY}`, C.warn);
    y += 40;
  }
  rule();
  y += 20;

  // Вопросы
  for (const q of r.questions) {
    y += 34;
    const mark = verdict(q);
    const sign = mark === "right" ? "✓" : mark === "wrong" ? "✗" : VERDICT_SIGN[mark];
    text(sign, PAD, `600 30px ${BODY}`, mark === "right" ? C.ok : mark === "wrong" ? C.bad : C.warn);
    text(`ВОПРОС ${q.number}`, PAD + 40, `22px ${BODY}`, C.muted);
    text(`${formatScore(q.earned)} / ${formatScore(q.points)}`, W - PAD, `600 30px ${HEAD}`, C.text, "right");
    y += 18;
    if (q.text) {
      const font = `600 36px ${HEAD}`;
      for (const line of layout(ctx, q.text, font, 36, C.text, INNER, 40, formulas)) {
        y += line.h;
        if (!dry) drawLine(ctx, line, PAD, y, font, C.text);
      }
      y += 16;
    }
    image(q.imageId, INNER);
    if (!q.answered) {
      y += 26;
      text("Нет ответа", PAD, `italic 24px ${BODY}`, C.muted);
      y += 6;
    }
    // Строки разбора: варианты ответа либо строки типов без вариантов (краткий ответ, соответствие, порядок).
    const stateColor = { right: C.ok, wrong: C.bad, plain: C.muted };
    const rows: { text: string; imageId: string | null; chosen: boolean; color: string; note: string }[] = hasReviewLines(q.type)
      ? reviewLines(q).map((l) => ({
          text: l.text,
          imageId: null,
          chosen: l.state === "wrong" || !!l.note?.startsWith("ваш"),
          color: stateColor[l.state],
          note: l.note ?? "",
        }))
      : q.options.map((o) => ({
          text: o.text,
          imageId: o.imageId,
          chosen: o.chosen,
          color: o.correct === true ? C.ok : !o.chosen ? C.muted : o.correct === false ? C.bad : q.isCorrect ? C.ok : C.bad,
          note: o.chosen && o.correct === true ? "ваш ответ · верно" : o.correct === true ? "верный" : o.chosen ? "ваш ответ" : "",
        }));
    for (const o of rows) {
      const { color, note } = o;
      const optFont = `28px ${BODY}`;
      const lines = layout(ctx, o.text || "(картинка)", optFont, 28, color, INNER - 240, 36, formulas);
      y += Math.max(38, (lines[0]?.h ?? 36) + 2);
      if (!dry) {
        ctx.beginPath();
        ctx.arc(PAD + 9, y - 9, 8, 0, Math.PI * 2);
        ctx.strokeStyle = color;
        ctx.lineWidth = 2;
        ctx.stroke();
        if (o.chosen) {
          ctx.fillStyle = color;
          ctx.fill();
        }
      }
      lines.forEach((line, i) => {
        if (i) y += line.h;
        if (!dry) drawLine(ctx, line, PAD + 34, y, optFont, color);
      });
      if (note) text(note, W - PAD, `italic 22px ${BODY}`, color, "right");
      if (o.imageId) {
        y += 14;
        image(o.imageId, 360, PAD + 34);
      }
    }
    y += 28;
    rule();
  }
  y += 40;
  text("Сохранено в Тесторе", PAD, `italic 22px ${BODY}`, C.muted);
  return y + PAD - 20;
}

/** JPG-файл с разбором. */
export async function renderReportImage(report: AttemptReport): Promise<File> {
  // Шрифты страницы уже загружены, но нужные начертания могли ещё не понадобиться — догружаем.
  await Promise.all(
    [`600 52px ${HEAD}`, `400 190px ${HEAD}`, `28px ${BODY}`, `italic 22px ${BODY}`].map((f) =>
      document.fonts?.load(f, "Тестор 0123").catch(() => []),
    ),
  );
  const images = await loadImages(report);
  const formulas = await loadFormulas(report);
  const paint = async (f: Formulas) => {
    const canvas = document.createElement("canvas");
    const ctx = canvas.getContext("2d")!;
    const height = Math.ceil(draw(ctx, report, images, f, true));
    canvas.width = W;
    canvas.height = height;
    ctx.fillStyle = C.bg;
    ctx.fillRect(0, 0, W, height);
    ctx.textBaseline = "alphabetic";
    draw(ctx, report, images, f, false);
    return new Promise<Blob>((resolve, reject) =>
      canvas.toBlob((b) => (b ? resolve(b) : reject(new Error("Не удалось создать картинку"))), "image/jpeg", 0.9),
    );
  };
  let blob: Blob;
  try {
    blob = await paint(formulas);
  } catch (e) {
    // Старый Safari может «запачкать» canvas картинками формул — рисуем формулы текстом.
    if (!formulas.size) throw e;
    blob = await paint(new Map());
  }
  const safe = `${report.title} — ${report.name}`.replace(/[\\/:*?"<>|]/g, "_");
  return new File([blob], `Разбор — ${safe}.jpg`, { type: "image/jpeg" });
}

/** Сохранить картинку: на телефоне — через «Поделиться» (там «Сохранить изображение»), иначе — скачать. */
export async function saveImage(file: File): Promise<void> {
  const nav = navigator as Navigator & { canShare?: (d: { files: File[] }) => boolean };
  if (nav.canShare?.({ files: [file] })) {
    try {
      await nav.share({ files: [file], title: file.name });
      return;
    } catch (e) {
      if (e instanceof DOMException && e.name === "AbortError") return; // ученик закрыл окно
    }
  }
  const url = URL.createObjectURL(file);
  const a = document.createElement("a");
  a.href = url;
  a.download = file.name;
  document.body.appendChild(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}
