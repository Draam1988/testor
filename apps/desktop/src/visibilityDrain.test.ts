import { describe, expect, it } from "vitest";
import { drainQueue, VisibilityQueue, type VisibilityEvent } from "../../student/src/visibilityQueue";

const filled = (n: number) => {
  const queue = new VisibilityQueue("t", "w");
  for (let i = 0; i < n; i++) queue.record(i % 2 === 0, 1000 + i);
  return queue;
};

describe("отправка уходов", () => {
  it("отклонённый пакет разбирается по одному, теряется только негодное событие", async () => {
    const queue = filled(250);
    const bad = queue.batch()[3].id;
    const got: VisibilityEvent[] = [];
    let requests = 0;
    await drainQueue(queue, async (events) => {
      requests++;
      if (events.some((e) => e.id === bad)) return 409;
      got.push(...events);
      return 200;
    });
    expect(got).toHaveLength(249);
    expect(queue.batch()).toEqual([]);
    expect(requests).toBeLessThan(10);
  });

  it("сбой сервера и обрыв связи оставляют очередь", async () => {
    const queue = filled(3);
    await drainQueue(queue, async () => 500);
    expect(queue.batch()).toHaveLength(3);
    await expect(drainQueue(queue, () => Promise.reject(new Error("нет связи")))).rejects.toThrow();
    expect(queue.batch()).toHaveLength(3);
  });

  it("подписи больше нет — очередь очищается", async () => {
    const queue = filled(150);
    await drainQueue(queue, async () => 401);
    expect(queue.batch()).toEqual([]);
  });
});
