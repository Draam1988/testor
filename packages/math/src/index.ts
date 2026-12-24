// Показ формул: LaTeX → SVG (MathJax). Контуры вместо шрифтов — одинаково везде, без интернета,
// и годится для рисования на canvas (разбор картинкой) и печати.
import { mathjax } from "mathjax-full/js/mathjax.js";
import { TeX } from "mathjax-full/js/input/tex.js";
import { SVG } from "mathjax-full/js/output/svg.js";
import { liteAdaptor } from "mathjax-full/js/adaptors/liteAdaptor.js";
import { RegisterHTMLHandler } from "mathjax-full/js/handlers/html.js";
import "mathjax-full/js/input/tex/base/BaseConfiguration.js";
import "mathjax-full/js/input/tex/ams/AmsConfiguration.js";
import "mathjax-full/js/input/tex/noundefined/NoUndefinedConfiguration.js";
import "mathjax-full/js/input/tex/configmacros/ConfigMacrosConfiguration.js";
import type { MmlNode } from "mathjax-full/js/core/MmlTree/MmlNode.js";
import { splitMathWithFractions } from "@testor/shared";

const adaptor = liteAdaptor();
RegisterHTMLHandler(adaptor);
const doc = mathjax.document("", {
  InputJax: new TeX({
    packages: ["base", "ams", "noundefined", "configmacros"],
    // Команды, которые пишет редактор формул (MathLive), а MathJax не знает: без них показал бы
    // формулу сырым текстом. Пустые места и оформление не рисуются, школьные tg/ctg — функции.
    macros: {
      placeholder: ["{}", 1],
      degree: ["{}^{\\circ}"],
      tg: ["\\operatorname{tg}"],
      ctg: ["\\operatorname{ctg}"],
      sh: ["\\operatorname{sh}"],
      ch: ["\\operatorname{ch}"],
      th: ["\\operatorname{th}"],
      cth: ["\\operatorname{cth}"],
      cosec: ["\\operatorname{cosec}"],
      cotg: ["\\operatorname{cotg}"],
      class: ["#2", 2],
      cssId: ["#2", 2],
      htmlId: ["#2", 2],
      htmlData: ["#3", 3],
    },
  }),
  // fontCache: "none" — каждый SVG самодостаточен (нужно для canvas и копирования в печать).
  OutputJax: new SVG({ fontCache: "none" }),
});

/** Этим формула из чужого теста могла бы стать ссылкой, обратиться наружу или закрыть собой страницу (`\mmlToken`). */
const UNSAFE = ["href", "src", "id", "class", "style", "background", "fontfamily"];
doc.inputJax[0].postFilters.add(({ data }: { data: { root: MmlNode } }) => {
  data.root.walkTree((node) => {
    const all = (node as MmlNode).attributes?.getAllAttributes() ?? {};
    for (const name of Object.keys(all)) if (UNSAFE.includes(name) || /[():<>&;]/.test(String(all[name]))) Reflect.deleteProperty(all, name);
  });
});

/** Длиннее школьных формул не бывает, а рисунок занял бы мегабайты. */
const MAX_LATEX = 3000;

const cache = new Map<string, string>();

/** SVG формулы; размеры — в ex, цвет — currentColor (наследует цвет текста). */
export function latexToSvg(latex: string): string {
  if (latex.length > MAX_LATEX) return escapeHtml(latex);
  let svg = cache.get(latex);
  if (!svg) {
    try {
      svg = adaptor.innerHTML(doc.convert(latex, { display: false })); // снаружи — <mjx-container>, внутри — <svg>
    } catch {
      // Слишком глубокая формула: лучше её запись, чем текст предыдущего вопроса или пустое окно.
      svg = escapeHtml(latex);
    }
    cache.set(latex, svg);
  }
  return svg;
}

const escapeHtml = (s: string) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

/** Текст с формулами → HTML: текст экранирован, формулы — <span class="math"><svg…></span>. */
export function mathTextToHtml(text: string): string {
  return splitMathWithFractions(text)
    .map((p) => (p.kind === "text" ? escapeHtml(p.value) : `<span class="math">${latexToSvg(p.value)}</span>`))
    .join("");
}
