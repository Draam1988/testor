import { describe, expect, it } from "vitest";
import { FocusWatch, takesFocus } from "../../student/src/focusWatch";

describe("потеря фокуса", () => {
  it("сообщает о чужом окне и уточняет длительность тем же id", () => {
    const w = new FocusWatch();
    w.blur(1000, false);
    expect(w.tick(1500)).toBeNull();
    const first = w.tick(2100)!;
    expect(first).toMatchObject({ mono: 1000, ms: 1100 });
    expect(w.tick(3000)).toBeNull();
    expect(w.tick(7200)).toEqual({ ...first, ms: 6200 });
    expect(w.focus(8000)).toEqual({ ...first, ms: 7000 });
    expect(w.focus(9000)).toBeNull();
  });
  it("молчит о клавиатуре, коротком касании и настоящем уходе", () => {
    const w = new FocusWatch();
    w.blur(0, true);
    expect(w.tick(60_000)).toBeNull();
    w.blur(0, false);
    expect(w.focus(900)).toBeNull();
    w.blur(1000, false);
    expect(w.focus(2500)).toMatchObject({ mono: 1000, ms: 1500 }); // страница скрылась
    expect(w.focus(60_000)).toBeNull();
    expect(takesFocus({ tagName: "TEXTAREA" } as Element)).toBe(true);
    expect(takesFocus({ tagName: "BUTTON" } as Element)).toBe(false);
    expect(takesFocus(null)).toBe(false);
  });
});
