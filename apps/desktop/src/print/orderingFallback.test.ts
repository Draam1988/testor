import { expect, it } from "vitest";
import { newQuestion } from "../model";
import { paperQuestion } from "./paperOrder";

// Раньше попадалось примерно одно зерно из 59 тысяч: десять перемешиваний подряд давали верный порядок.
it("«Порядок», одинаковый с обоих концов, никогда не печатается готовым", () => {
  const items = ["А", "Б", "А"].map((text, i) => ({ id: `i${i}`, text, imageId: null }));
  const q = { ...newQuestion("ordering"), id: "q", data: { items } };
  let ready = 0;
  for (let seed = 0; seed < 300_000; seed++) {
    const body = paperQuestion(q, seed, false);
    if (body.kind === "ordering" && body.items.map((i) => i.text).join("") === "АБА") ready++;
  }
  expect(ready).toBe(0);
});
