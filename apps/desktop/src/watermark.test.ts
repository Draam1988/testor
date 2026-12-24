import { expect, it } from "vitest";
import { watermark } from "../../student/src/questionGuard";

it("имя с особыми знаками не ломает узор", () => {
  const url = watermark(`Д'Артаньян <b> & "Ко"`);
  expect(url).toMatch(/^url\("data:image\/svg\+xml,[^"]*"\)$/);
  expect(decodeURIComponent(url)).toContain(`Д'Артаньян &lt;b> &amp; "Ко"`);
});

it("длинное имя обрезается", () => {
  expect(decodeURIComponent(watermark("я".repeat(200)))).toContain(`>${"я".repeat(40)}<`);
});
