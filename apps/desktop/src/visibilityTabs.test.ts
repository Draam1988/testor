import { expect, it } from "vitest";
import { VisibilityQueue } from "../../student/src/visibilityQueue";

it("two tabs share the queue but keep their own state", () => {
  const data = new Map<string, string>();
  const storage = { getItem: (k: string) => data.get(k) ?? null, setItem: (k: string, v: string) => { data.set(k, v); } };
  const [a, b] = [new VisibilityQueue("t", "w", storage), new VisibilityQueue("t", "w", storage)];
  a.record(false, 100, { load: "a", mono: 1, question: "q1" });
  a.record(false, 110, { load: "a", mono: 11 });
  b.record(false, 200, { load: "b", mono: 0 });
  a.record(true, 210, { load: "a", mono: 111 });
  b.record(true, 300, { load: "b", mono: 100 });
  expect(b.batch().map((e) => [e.load, e.mono, e.hidden])).toEqual([["a", 1, false], ["b", 0, false], ["a", 111, true], ["b", 100, true]]);
  expect(b.batch()[0].question).toBe("q1");
});
