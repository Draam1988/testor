import { describe, it, expect } from "vitest";
import { loadPending, savePending } from "../../student/src/pending";
import { DraftSaver } from "./draftSaver";

describe("review regressions", () => {
  it("keeps pending answers with the original identity and ignores legacy unscoped entries", () => {
    const data = new Map<string, string>();
    const storage = { getItem: (k: string) => data.get(k) ?? null, setItem: (k: string, v: string) => { data.set(k, v); }, removeItem: (k: string) => { data.delete(k); } };
    savePending("work", "alice", { q: ["a"] }, storage);
    expect(loadPending("work", "alice", storage)).toEqual({ q: ["a"] });
    expect(loadPending("work", "bob", storage)).toEqual({});
    data.set("testor.pending.legacy", JSON.stringify({ q: ["a"] }));
    expect(loadPending("legacy", "bob", storage)).toEqual({});
  });
  it("retries an unchanged draft after a write failure", async () => {
    const saver = new DraftSaver();
    let stored = "";
    await expect(saver.save(1, async () => { throw Error("disk unavailable"); })).rejects.toThrow();
    await saver.save(1, async () => { stored = "revision 1"; });
    expect(stored).toBe("revision 1");
  });
});
