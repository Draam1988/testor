import { expect, it } from "vitest";
import { loadPending, stillPending, updatePending } from "../../student/src/pending";

it("две вкладки одной работы не затирают очередь друг друга", () => {
  const data = new Map<string, string>();
  const storage = {
    getItem: (k: string) => data.get(k) ?? null,
    setItem: (k: string, v: string) => void data.set(k, v),
    removeItem: (k: string) => void data.delete(k),
  } as unknown as Storage;
  const queue = () => loadPending("w", "t", storage);
  updatePending("w", "t", { added: { q1: ["a"] } }, storage); // первая вкладка
  updatePending("w", "t", { added: { q2: "5" } }, storage); // вторая
  expect(queue()).toEqual({ q1: ["a"], q2: "5" });
  updatePending("w", "t", { added: { q1: ["b"] } }, storage); // передумал, пока «a» отправлялся
  updatePending("w", "t", { sent: { q1: ["a"] } }, storage);
  expect(queue()).toEqual({ q1: ["b"], q2: "5" });
  updatePending("w", "t", { sent: { q1: ["b"], q2: "5" } }, storage);
  expect(data.size).toBe(0);
});

it("ответ, который другая вкладка заменила или отправила, больше не ждёт", () => {
  const data = new Map<string, string>();
  const storage = {
    getItem: (k: string) => data.get(k) ?? null,
    setItem: (k: string, v: string) => void data.set(k, v),
    removeItem: (k: string) => void data.delete(k),
  } as unknown as Storage;
  updatePending("w", "t", { added: { q1: ["a"] } }, storage);
  expect(stillPending("w", "t", "q1", ["a"], storage)).toBe(true);
  updatePending("w", "t", { added: { q1: ["b"] } }, storage);
  expect(stillPending("w", "t", "q1", ["a"], storage)).toBe(false);
  updatePending("w", "t", { sent: { q1: ["b"] } }, storage);
  expect(stillPending("w", "t", "q1", ["b"], storage)).toBe(false);
  // Хранилище недоступно: ответ ждёт в памяти.
  updatePending("w", "t2", { added: { q1: ["a"] } }, undefined);
  expect(stillPending("w", "t2", "q1", ["a"], undefined)).toBe(true);
});
