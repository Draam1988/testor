import { useEffect, useRef } from "preact/hooks";
import { TOKEN_HEADER } from "@testor/shared";
import { storedVisibilityQueues, VisibilityQueue } from "./visibilityQueue";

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
          while (true) {
            const events = pending.batch();
            if (!events.length) break;
            const controller = new AbortController();
            const timeout = setTimeout(() => controller.abort(), 10_000);
            try {
              const response = await fetch("/api/work/activity", {
                method: "POST", keepalive: true, signal: controller.signal,
                headers: { "content-type": "application/json", [TOKEN_HEADER]: owner },
                body: JSON.stringify({ workId: id, events }),
              });
              if (!response.ok) {
                // Deleted work / revoked identity cannot receive more events.
                if ([401, 403, 404].includes(response.status)) pending.acknowledge(events.map((e) => e.id));
                break;
              }
              pending.acknowledge(events.map((e) => e.id));
            } finally { clearTimeout(timeout); }
          }
        }
      } catch { /* durable queue is retried on return / reconnection */ }
      finally { sending = false; }
    };
    const changed = () => {
      if (active && queue) queue.record(document.visibilityState === "hidden", Date.now() + offset.current);
      void flush();
    };
    const leaving = () => {
      if (active && queue) queue.record(true, Date.now() + offset.current);
      void flush();
    };
    changed();
    document.addEventListener("visibilitychange", changed);
    window.addEventListener("pagehide", leaving);
    window.addEventListener("pageshow", changed);
    window.addEventListener("online", changed);
    const retry = setInterval(flush, 2000);
    return () => {
      clearInterval(retry);
      document.removeEventListener("visibilitychange", changed);
      window.removeEventListener("pagehide", leaving);
      window.removeEventListener("pageshow", changed);
      window.removeEventListener("online", changed);
      void flush();
    };
  }, [token, workId, active]);
}
