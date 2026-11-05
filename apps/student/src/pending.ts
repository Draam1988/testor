import type { Answer } from "@testor/shared";
export type Answers = Record<string, Answer>;
export const pendingKey = (workId: string, token: string) => `testor.pending.v2.${encodeURIComponent(token)}.${encodeURIComponent(workId)}`;
export function loadPending(workId: string, token: string, storage: Pick<Storage, "getItem">): Answers {
  try {
    const value = JSON.parse(storage.getItem(pendingKey(workId, token)) ?? "{}");
    return value && typeof value === "object" && !Array.isArray(value) ? value : {};
  } catch { return {}; }
}
export function savePending(workId: string, token: string, answers: Answers, storage: Pick<Storage, "setItem" | "removeItem">) {
  try {
    if (Object.keys(answers).length) storage.setItem(pendingKey(workId, token), JSON.stringify(answers));
    else storage.removeItem(pendingKey(workId, token));
  } catch { /* Keep in-memory answers when storage is unavailable. */ }
}
