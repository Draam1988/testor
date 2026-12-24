import { describe, expect, it } from "vitest";
import { loadDrafts, saveDrafts } from "../../student/src/drafts";
import { storedPending } from "../../student/src/pending";

function fakeStorage(full = false): Storage {
  const s: Record<string, string> = Object.create({
    getItem: (k: string) => s[k] ?? null,
    setItem: (k: string, v: string) => { if (full) throw new Error("quota"); s[k] = v; },
    removeItem: (k: string) => { delete s[k]; },
  });
  return s as unknown as Storage;
}

describe("черновики при запрете перевыбора", () => {
  it("переживают перезагрузку и не попадают в очередь отправки", () => {
    const s = fakeStorage();
    saveDrafts("w", "t", { q: ["a"] }, s);
    expect(loadDrafts("w", "t", s)).toEqual({ q: ["a"] });
    expect(storedPending(s)).toEqual([]);
  });

  it("чужой подписи не видны и стираются при открытии другой работы", () => {
    const s = fakeStorage();
    s.setItem("testor.token", "t");
    saveDrafts("w", "t", { q: "моё" }, s);
    expect(loadDrafts("w", "другой", s)).toEqual({});
    expect(Object.keys(s)).toEqual(["testor.token"]);
  });

  it("вторая вкладка не стирает черновики первой", () => {
    const s = fakeStorage();
    saveDrafts("w", "t", { q1: ["a"] }, s);
    saveDrafts("w", "t", { q4: ["b"] }, s);
    saveDrafts("w", "t", { q1: ["c"] }, s);
    expect(loadDrafts("w", "t", s)).toEqual({ q1: ["c"], q4: ["b"] });
  });

  it("испорченная запись и полное хранилище не мешают работе", () => {
    const s = fakeStorage();
    s.setItem("testor.drafts.v1.t.w", "{");
    expect(loadDrafts("w", "t", s)).toEqual({});
    saveDrafts("w", "t", { q: "x" }, fakeStorage(true));
    expect(loadDrafts("w", "t", undefined)).toEqual({});
  });
});
