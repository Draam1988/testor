import { describe, expect, it } from "vitest";
import { verdict } from "@testor/shared";

describe("отметка вопроса в разборе", () => {
  it("непроверенный и частичный ответ — не ошибка", () => {
    expect(verdict({ isCorrect: true, earned: 5, pending: false })).toBe("right");
    expect(verdict({ isCorrect: false, earned: 0.5, pending: false })).toBe("partial");
    expect(verdict({ isCorrect: false, earned: 0, pending: true })).toBe("pending");
    expect(verdict({ isCorrect: false, earned: 0, pending: false })).toBe("wrong");
  });
});
