import { expect, it } from "vitest";
import { storedVisibilityQueues, VisibilityQueue } from "../../student/src/visibilityQueue";
it("replays offline transitions without duplicating them or losing newer events on acknowledgement", () => {
  const data = new Map<string, string>();
  const storage = { getItem: (k: string) => data.get(k) ?? null, setItem: (k: string, v: string) => { data.set(k, v); } };
  const q = new VisibilityQueue("alice", "work", storage);
  q.record(false, 100); q.record(true, 200); q.record(true, 210);
  const sent = q.batch();
  expect(sent.map(e => e.hidden)).toEqual([false, true]);
  q.record(false, 300);
  q.acknowledge(sent.map(e => e.id));
  const reopened = new VisibilityQueue("alice", "work", storage);
  expect(reopened.batch().map(e => [e.at, e.hidden])).toEqual([[300, false]]);
  expect(new VisibilityQueue("bob", "work", storage).batch()).toEqual([]);
  expect(new VisibilityQueue("alice", "other", storage).batch()).toEqual([]);
});

it("retains new events in memory if local storage starts rejecting writes", () => {
  let value: string | null = null;
  let fail = false;
  const storage = { getItem: () => value, setItem: (_k: string, v: string) => { if (fail) throw Error("quota"); value = v; } };
  const q = new VisibilityQueue("a", "w", storage);
  q.record(false, 100);
  fail = true;
  q.record(true, 200);
  expect(q.batch().map(e => e.hidden)).toEqual([false, true]);
  q.acknowledge(q.batch().map(e => e.id));
  expect(q.batch()).toEqual([]);
});

it("discovers unfinished queues with original tokens after the current identity is cleared", () => {
  const storage = {
    getItem(k: string): string | null { return (this as unknown as Record<string, string>)[k] ?? null; },
    setItem(k: string, v: string) { (this as unknown as Record<string, string>)[k] = v; },
  };
  new VisibilityQueue("old.token", "work.1", storage).record(true, 100);
  const finished = new VisibilityQueue("other-token", "work-2", storage);
  finished.record(false, 100);
  finished.acknowledge(finished.batch().map(e => e.id));
  const queues = storedVisibilityQueues(storage);
  expect(queues.map(({ token, workId }) => [token, workId])).toEqual([["old.token", "work.1"]]);
  expect(queues[0].queue.batch()[0].hidden).toBe(true);
});
