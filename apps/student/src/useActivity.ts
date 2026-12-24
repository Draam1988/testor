import { useEffect, useRef } from "preact/hooks";
import { TOKEN_HEADER } from "@testor/shared";
import { drainQueue, storedVisibilityQueues, VisibilityQueue, type VisibilityEvent } from "./visibilityQueue";

/** Эта загрузка страницы: счётчик performance.now() сравним только внутри неё. */
const load = Math.random().toString(36).slice(2, 12);
const mono = () => Math.round(performance.now());
let question: string | undefined;
/** Экран работы сообщает, какой вопрос видит ученик. */
export const setActivityQuestion = (id: string | undefined) => { question = id; };

async function send(token: string, workId: string, events: VisibilityEvent[]) {
  const controller = new AbortController();
  const timeout = setTimeout(() => controller.abort(), 10_000);
  try {
    const response = await fetch("/api/work/activity", {
      method: "POST", keepalive: true, signal: controller.signal,
      headers: { "content-type": "application/json", [TOKEN_HEADER]: token },
      body: JSON.stringify({ workId, load, mono: mono(), events }),
    });
    return response.status;
  } finally { clearTimeout(timeout); }
}

/** Visibility events are pushed immediately; failures remain queued for the next connection. */
export function useActivity(token: string | null, workId: string | null, active: boolean, clockOffset: number) {
  const offset = useRef(clockOffset);
  offset.current = clockOffset;
  useEffect(() => {
    let storage: Storage | undefined;
    try { storage = localStorage; } catch { /* private browsing */ }
    // Replay all saved queues with their original tokens, even after sign-out/lesson end.
    let queues: ReturnType<typeof storedVisibilityQueues> = [];
    try { queues = storedVisibilityQueues(storage); } catch { /* storage unavailable */ }
    const queue = token && workId ? new VisibilityQueue(token, workId, storage) : null;
    if (queue && token && workId) {
      queues = queues.filter((item) => item.token !== token || item.workId !== workId);
      queues.push({ token, workId, queue });
    }
    let sending = false;
    const flush = async () => {
      if (sending) return;
      sending = true;
      try {
        for (const { token: owner, workId: id, queue: pending } of queues) {
          await drainQueue(pending, (events) => send(owner, id, events));
        }
      } catch { /* durable queue is retried on return / reconnection */ }
      finally { sending = false; }
    };
    const record = (hidden: boolean) => {
      if (active && queue) queue.record(hidden, Date.now() + offset.current, { load, mono: mono(), question });
    };
    const leave = () => {
      record(true);
      // Страницу могут заморозить в любой миг: прежняя отправка, если идёт, не ждётся. Повтор сервер узнаёт по id.
      if (sending && token && workId && queue) {
        const events = queue.batch().slice(-20);
        if (events.length) void send(token, workId, events).catch(() => {});
      }
      void flush();
    };
    const changed = () => {
      if (document.visibilityState === "hidden") return leave();
      record(false);
      void flush();
    };
    const online = () => void flush();
    changed();
    document.addEventListener("visibilitychange", changed);
    window.addEventListener("pagehide", leave);
    document.addEventListener("freeze", leave);
    document.addEventListener("resume", changed);
    window.addEventListener("pageshow", changed);
    window.addEventListener("online", online);
    const retry = setInterval(() => {
      if (active && queue && document.visibilityState === "visible") queue.reclaim(Date.now() + offset.current, { load, mono: mono(), question });
      void flush();
    }, 2000);
    return () => {
      clearInterval(retry);
      document.removeEventListener("visibilitychange", changed);
      window.removeEventListener("pagehide", leave);
      document.removeEventListener("freeze", leave);
      document.removeEventListener("resume", changed);
      window.removeEventListener("pageshow", changed);
      window.removeEventListener("online", online);
      void flush();
    };
  }, [token, workId, active]);
}
