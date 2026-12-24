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

  it("степень без $…$ рисуется формулой, слова вокруг — текст", () => {
    const html = mathTextToHtml("Чему равно 2^3?");
    expect(html).toContain("Чему равно <span class=\"math\">");
    expect(html).not.toContain("2^3");
    expect(mathTextToHtml("a^2-2ab+b^2")).not.toContain("a^2");
  });

  it("команды редактора формул (MathLive) показываются, а не сырым текстом", () => {
    for (const latex of ["\\tg x", "\\ctg\\alpha", "45\\degree", "\\placeholder{}^{2}", "\\dfrac{1}{\\placeholder{}}", "\\class{ML__box-placeholder}{\\blacksquare}"]) {
      expect(latexToSvg(latex)).not.toContain('fill="red"');
    }
    expect(latexToSvg("\\tg x")).toBe(latexToSvg("\\operatorname{tg} x"));
    expect(latexToSvg("45\\degree")).toBe(latexToSvg("45{}^{\\circ}"));
    // Незнакомая команда по-прежнему видна — красным текстом.
    expect(latexToSvg("\\nope")).toContain('fill="red"');
  });
});

describe("формула из чужого теста", () => {
  it("не становится ссылкой и не обращается наружу", () => {
    const attrs = ['href="javascript:alert(1)"', "href='http://a.b'", 'style="background-image:url(http://a.b)"', 'id="root"', 'class="x"', 'mathcolor="url(http://a.b)"', 'mathbackground="url(http://a.b)"', 'fontfamily="x;y:z"'];
    for (const attr of attrs) {
      const svg = latexToSvg(`\\mmlToken{mi}[${attr}]{x}`);
      expect(svg).toContain("<svg");
      expect(svg, attr).not.toMatch(/<a[\s>]|href|javascript|a\.b|id="root"|class="x"|x;y/);
    }
  });

  it("картинка с чужого адреса не вставляется", () => {
    expect(latexToSvg('\\mmlToken{mglyph}[src="//a.b/x.png" width="1em" height="1em"]{}')).not.toMatch(/<image|href/);
  });

  it("длинный текст показывается сразу, явные формулы в нём остаются", () => {
    const started = Date.now();
    for (const long of ["(".repeat(100_000) + "x^2", "1" + " ".repeat(100_000) + "x^2", "1".repeat(100_000)]) mathTextToHtml(long);
    expect(mathTextToHtml("слово ".repeat(2000) + "$x^2$")).toContain("<svg");
    expect(mathTextToHtml(`$${"x ".repeat(10_000)}$`)).not.toContain("<svg");
    expect(Date.now() - started).toBeLessThan(2000);
  });

  it("слишком глубокая показывается записью, соседний текст цел", () => {
    const deep = "\\sqrt{".repeat(5000) + "<b>" + "}".repeat(5000);
    expect(mathTextToHtml(`Вопрос $${deep}$ и всё`)).toMatch(/^Вопрос .*&lt;b&gt;.* и всё$/);
  });
});
