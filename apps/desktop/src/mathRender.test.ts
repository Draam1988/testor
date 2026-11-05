import { describe, expect, it } from "vitest";
import { latexToSvg, mathTextToHtml } from "@testor/math";

describe("показ формул", () => {
  it("LaTeX → SVG без шрифтов", () => {
    const svg = latexToSvg("\\frac{1}{2}");
    expect(svg.startsWith("<svg")).toBe(true);
    expect(svg).toContain("currentColor");
    expect(svg).not.toContain("<text"); // только контуры — шрифты не нужны
  });

  it("ошибка в формуле не роняет показ", () => {
    expect(latexToSvg("\\frac{1}{")).toContain("<svg"); // MathJax рисует красное сообщение
  });

  it("текст с формулами → HTML, текст экранирован", () => {
    const html = mathTextToHtml("a<b $x^2$");
    expect(html).toContain("a&lt;b ");
    expect(html).toContain('<span class="math">');
  });

  it("обычные числовые дроби показывает с горизонтальной чертой", () => {
    const html = mathTextToHtml("Ответ: 2/3");
    expect(html).toContain("Ответ: ");
    expect(html).toContain('<span class="math">');
    expect(html).toContain('data-mml-node="mfrac"');
    expect(html).not.toContain("2/3");
  });
});
