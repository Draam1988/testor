// Очередь неотправленных ответов на телефоне. Хранится по подписи и работе, поэтому
// переживает перезагрузку страницы, конец работы и конец урока.
import type { Answer } from "@testor/shared";
export type Answers = Record<string, Answer>;
const PREFIX = "testor.pending.v2.";
export const pendingKey = (workId: string, token: string) => `${PREFIX}${encodeURIComponent(token)}.${encodeURIComponent(workId)}`;

/** Запасное место, когда localStorage недоступен (приватный режим): до закрытия страницы. */
const memory = new Map<string, Answers>();

function parse(raw: string | null): Answers {
  try {
    const value = JSON.parse(raw ?? "{}");
    return value && typeof value === "object" && !Array.isArray(value) ? value : {};
  } catch { return {}; }
}

export function loadPending(workId: string, token: string, storage?: Pick<Storage, "getItem">): Answers {
  const key = pendingKey(workId, token);
  try {
    return memory.get(key) ?? parse(storage?.getItem(key) ?? null);
  } catch { return {}; }
}

export function savePending(workId: string, token: string, answers: Answers, storage?: Pick<Storage, "setItem" | "removeItem">) {
  const key = pendingKey(workId, token);
  const empty = !Object.keys(answers).length;
  memory.delete(key);
  try {
    if (!storage) throw new Error("no storage");
    if (empty) storage.removeItem(key);
    else storage.setItem(key, JSON.stringify(answers));
  } catch {
    if (!empty) memory.set(key, { ...answers });
  }
}

/**
 * Меняет в очереди только названные ответы: `sent` — ушли, `added` — новые. Очередь перечитывается —
 * вторая вкладка той же работы могла добавить свои. Ответ, изменённый после отправки, остаётся.
 */
export function updatePending(workId: string, token: string, change: { added?: Answers; sent?: Answers }, storage?: Storage) {
  const queue = { ...loadPending(workId, token, storage) };
  for (const [qid, answer] of Object.entries(change.sent ?? {})) {
    if (JSON.stringify(queue[qid]) === JSON.stringify(answer)) delete queue[qid];
  }
  savePending(workId, token, { ...queue, ...change.added }, storage);
}

/** Ответ всё ещё ждёт отправки именно в этом виде? Нет — другая вкладка его уже отправила или заменила. */
export function stillPending(workId: string, token: string, qid: string, answer: Answer, storage?: Pick<Storage, "getItem">) {
  return JSON.stringify(loadPending(workId, token, storage)[qid]) === JSON.stringify(answer);
}

export interface PendingQueue { token: string; workId: string; answers: Answers }

/** Все непустые очереди на телефоне — в том числе от прошлых подписей и работ. */
export function storedPending(storage?: Storage): PendingQueue[] {
  const queues: PendingQueue[] = [];
  const add = (key: string, answers: Answers) => {
    const parts = key.slice(PREFIX.length).split(".");
    if (parts.length !== 2 || !Object.keys(answers).length) return;
    try {
      queues.push({ token: decodeURIComponent(parts[0]), workId: decodeURIComponent(parts[1]), answers });
    } catch { /* испорченный ключ */ }
  };
  try {
    for (const key of Object.keys(storage ?? {})) {
      if (key.startsWith(PREFIX) && !memory.has(key)) add(key, parse(storage!.getItem(key)));
    }
  } catch { /* хранилище недоступно */ }
  memory.forEach((answers, key) => add(key, answers));
  return queues;
}
