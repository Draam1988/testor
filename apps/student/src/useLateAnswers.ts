// Ответы, которые не успели уйти до конца работы, отправляются отдельно: учитель увидит их
// с пометкой и решит, засчитать ли. Молча они не пропадают ни на телефоне, ни в журнале.
import { useCallback, useEffect, useRef, useState } from "preact/hooks";
import { ApiError, workLate } from "./api";
import { savePending, storedPending, type PendingQueue } from "./pending";
import { safeStorage } from "./token";

const RETRY_MS = 5000;

export interface LateState {
  /** Ещё не доставлены учителю. */
  waiting: number;
  /** Доставлены, но в балл не вошли. */
  notCounted: number;
}

/** `openWork` — работа, которую ученик пишет сейчас: её ответы шлёт сам экран работы. */
export function useLateAnswers(token: string | null, openWork: string | null, ready: boolean, onSent: () => void): LateState {
  const [state, setState] = useState<LateState>({ waiting: 0, notCounted: 0 });
  const refused = useRef(new Set<string>());
  const busy = useRef(false);
  const current = useRef({ token, openWork });
  current.current = { token, openWork };

  const send = useCallback(async () => {
    if (busy.current) return;
    busy.current = true;
    const storage = safeStorage();
    const isLate = (q: PendingQueue) =>
      !(q.token === current.current.token && q.workId === current.current.openWork) && !refused.current.has(q.token + q.workId);
    let sent = 0;
    try {
      for (const queue of storedPending(storage).filter(isLate)) {
        try {
          const res = await workLate(queue.token, queue.workId, queue.answers);
          if (res.open) continue;
          savePending(queue.workId, queue.token, {}, storage);
          sent += res.notCounted;
        } catch (e) {
          if (!(e instanceof ApiError) || e.retryable) break;
          // Эта подпись учителю больше неизвестна — повторять бессмысленно до перезагрузки страницы.
          refused.current.add(queue.token + queue.workId);
        }
      }
    } finally {
      busy.current = false;
    }
    const waiting = storedPending(storage).filter(isLate).reduce((n, q) => n + Object.keys(q.answers).length, 0);
    setState((s) => (s.waiting === waiting && !sent ? s : { waiting, notCounted: s.notCounted + sent }));
    if (sent) onSent();
  }, [onSent]);

  useEffect(() => {
    if (!ready) return;
    send();
    const timer = window.setInterval(send, RETRY_MS);
    return () => clearInterval(timer);
  }, [ready, token, openWork, send]);

  return state;
}
