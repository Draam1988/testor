// Ответы, которые не успели уйти до конца работы, отправляются отдельно: учитель увидит их
// с пометкой, но в балл они не войдут. Молча они не пропадают ни на телефоне, ни в журнале.
import { useCallback, useEffect, useRef, useState } from "preact/hooks";
import { ApiError, workLate } from "./api";
import { loadDelivered, saveDelivered } from "./lateDelivered";
import { storedPending, updatePending, type PendingQueue } from "./pending";
import { safeStorage } from "./token";

const RETRY_MS = 5000;
const count = (queues: PendingQueue[]) => queues.reduce((n, q) => n + Object.keys(q.answers).length, 0);

export interface LateState {
  /** Ещё не доставлены учителю. */
  waiting: number;
  /** Доставлены после конца работы: сколько ответов по каждой недавней работе. */
  delivered: Record<string, number>;
}

/** `openWork` — работа, которую ученик пишет сейчас: её ответы шлёт сам экран работы. */
export function useLateAnswers(token: string | null, openWork: string | null, ready: boolean, onSent: () => void): LateState {
  const [, redraw] = useState(0);
  /** Очереди, которые сейчас отправлять некуда: подпись неизвестна или работа ещё не закончилась. */
  const stuck = useRef(new Set<string>());
  const busy = useRef(false);
  const current = useRef({ token, openWork });
  current.current = { token, openWork };

  const late = () => storedPending(safeStorage()).filter((q) => !(q.token === current.current.token && q.workId === current.current.openWork));

  const send = useCallback(async () => {
    if (busy.current) return;
    busy.current = true;
    let sent = false;
    try {
      for (const queue of late()) {
        const key = queue.token + queue.workId;
        try {
          const res = await workLate(queue.token, queue.workId, queue.answers);
          if (res.open) {
            stuck.current.add(key);
            continue;
          }
          stuck.current.delete(key);
          updatePending(queue.workId, queue.token, { sent: queue.answers }, safeStorage());
          saveDelivered(queue.workId, res.notCounted, Date.now(), safeStorage());
          sent = true;
        } catch (e) {
          if (!(e instanceof ApiError) || e.status === 0) break; // связи нет — остальные тоже не уйдут
          // Сбой на одной очереди не держит остальные.
          if (!e.retryable) stuck.current.add(key);
        }
      }
    } finally {
      busy.current = false;
    }
    redraw((n) => n + 1);
    if (sent) onSent();
  }, [onSent]);

  useEffect(() => {
    if (!ready) return;
    send();
    const timer = window.setInterval(send, RETRY_MS);
    return () => clearInterval(timer);
  }, [ready, token, openWork, send]);

  // Считается при каждом показе: экран не должен сказать «можно закрыть», пока отправка только началась.
  return {
    waiting: count(late().filter((q) => !stuck.current.has(q.token + q.workId))),
    delivered: loadDelivered(Date.now(), safeStorage()),
  };
}
