import { describe, expect, it } from "vitest";
import { loadPending, savePending, storedPending } from "../../student/src/pending";
import { loadDelivered, saveDelivered } from "../../student/src/lateDelivered";

/** Хранилище, у которого ключи видны через Object.keys, как у localStorage. */
function fakeStorage(full = false): Storage {
  const s: Record<string, string> = Object.create({
    getItem: (k: string) => s[k] ?? null,
    setItem: (k: string, v: string) => { if (full) throw new Error("quota"); s[k] = v; },
    removeItem: (k: string) => { delete s[k]; },
  });
  return s as unknown as Storage;
}

describe("очередь неотправленных ответов", () => {
  it("находит очереди всех подписей и работ, пропуская пустые и чужие ключи", () => {
    const s = fakeStorage();
    savePending("w1", "t1", { q: ["a"] }, s);
    savePending("w2", "t 2", { q: "x" }, s);
    savePending("w3", "t1", {}, s);
    s.setItem("testor.token", "t1");
    s.setItem("testor.pending.v2.битый", "{");
    expect(storedPending(s).map((q) => [q.token, q.workId]).sort()).toEqual([["t 2", "w2"], ["t1", "w1"]]);
  });

  it("без места в хранилище держит ответы в памяти и отдаёт их один раз", () => {
    const s = fakeStorage(true);
    savePending("full", "t", { q: ["a"] }, s);
    expect(loadPending("full", "t", s)).toEqual({ q: ["a"] });
    expect(storedPending(s)).toEqual([{ token: "t", workId: "full", answers: { q: ["a"] } }]);
    savePending("full", "t", {}, s);
    expect(storedPending(s)).toEqual([]);
  });
});

describe("пометка о доставленных после конца", () => {
  it("помнит сутки и не показывает работы без таких ответов", () => {
    const s = fakeStorage();
    saveDelivered("w1", 2, 1000, s);
    saveDelivered("w2", 0, 1000, s);
    expect(loadDelivered(2000, s)).toEqual({ w1: 2 });
    expect(loadDelivered(1000 + 24 * 3600_000, s)).toEqual({});
  });
});
