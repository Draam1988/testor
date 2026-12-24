import { useEffect, useRef } from "preact/hooks";
import { TOKEN_HEADER } from "@testor/shared";
import { useInternetProbe } from "./useInternetProbe";
import { FocusWatch, takesFocus, type FocusLoss } from "./focusWatch";
import { drainQueue, storedVisibilityQueues, VisibilityQueue, type VisibilityEvent } from "./visibilityQueue";

/** Эта загрузка страницы: счётчик performance.now() сравним только внутри неё. */
const load = Math.random().toString(36).slice(2, 12);
const mono = () => Math.round(performance.now());
let question: string | undefined;
/** Экран работы сообщает, какой вопрос видит ученик. */
export const setActivityQuestion = (id: string | undefined) => { question = id; };

interface PhoneSignal extends FocusLoss { kind: "focus" | "internet"; at: number; load: string; question?: string }

async function send(token: string, workId: string, events: VisibilityEvent[], signals?: PhoneSignal[]) {
  const controller = new AbortController();
  const timeout = setTimeout(() => controller.abort(), 10_000);
  try {
    const response = await fetch("/api/work/activity", {
      method: "POST", keepalive: true, signal: controller.signal,
      headers: { "content-type": "application/json", [TOKEN_HEADER]: token },
      body: JSON.stringify({ workId, load, mono: mono(), events, signals }),
    });
    return response.status;
  } finally { clearTimeout(timeout); }
}

/** Visibility events are pushed immediately; failures remain queued for the next connection. */
export function useActivity(token: string | null, workId: string | null, active: boolean, clockOffset: number, probeUrl: string | null = null) {
  const internet = useRef<(found: boolean) => void>(() => {});
  useInternetProbe(probeUrl, active, (found) => internet.current(found));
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
    // Потеря фокуса живёт в памяти: пропадёт при перезагрузке — не страшно. Интернет переживает её.
    const signals = new Map<string, PhoneSignal>();
    const signalsKey = `testor.internet.v1.${token}.${workId}`;
    try {
      for (const s of JSON.parse(storage?.getItem(signalsKey) ?? "[]") as PhoneSignal[]) if (s?.kind === "internet" && s.id) signals.set(s.id, s);
    } catch { /* испорченная запись */ }
    const keepSignals = () => {
      const found = [...signals.values()].filter((s) => s.kind === "internet").slice(-50);
      try {
        if (found.length) storage?.setItem(signalsKey, JSON.stringify(found));
        else storage?.removeItem(signalsKey);
      } catch { /* хранилище недоступно */ }
    };
    const focus = new FocusWatch();
    const suspect = (lost: FocusLoss | null, kind: PhoneSignal["kind"] = "focus") => {
      if (lost) signals.set(lost.id, { ...lost, kind, at: Math.max(0, Math.round(Date.now() + offset.current - (mono() - lost.mono))), load, question });
    };
    // Удачи подряд — один признак с растущей длительностью.
    let found: FocusLoss | null = null;
    internet.current = (ok) => {
      if (!ok) { found = null; return; }
      const now = mono();
      found = found ? { ...found, ms: now - found.mono } : { id: `i${now}-${Math.random().toString(36).slice(2)}`, mono: now, ms: 0 };
      suspect(found, "internet");
      keepSignals();
      void flush();
    };
    const flush = async () => {
      if (sending) return;
      sending = true;
      try {
        for (const { token: owner, workId: id, queue: pending } of queues) {
          await drainQueue(pending, (events) => send(owner, id, events));
        }
        const batch = [...signals.values()].slice(0, 50);
        if (batch.length && token && workId) {
          const status = await send(token, workId, [], batch);
          if (status < 500) for (const s of batch) if (signals.get(s.id) === s) signals.delete(s.id);
          keepSignals();
        }
      } catch { /* durable queue is retried on return / reconnection */ }
      finally { sending = false; }
    };
    const record = (hidden: boolean) => {
      if (active && queue) queue.record(hidden, Date.now() + offset.current, { load, mono: mono(), question });
    };
    const leave = () => {
      suspect(focus.focus(mono())); // Дальше — уже уход.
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
    const blurred = () => {
      if (active && document.visibilityState === "visible") focus.blur(mono(), takesFocus(document.activeElement));
    };
    const focused = () => suspect(focus.focus(mono()));
    changed();
    document.addEventListener("visibilitychange", changed);
    window.addEventListener("pagehide", leave);
    document.addEventListener("freeze", leave);
    document.addEventListener("resume", changed);
    window.addEventListener("pageshow", changed);
    window.addEventListener("online", online);
    window.addEventListener("blur", blurred);
    window.addEventListener("focus", focused);
    const retry = setInterval(() => {
      if (active && queue && document.visibilityState === "visible") queue.reclaim(Date.now() + offset.current, { load, mono: mono(), question });
      suspect(focus.tick(mono()));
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
      window.removeEventListener("blur", blurred);
      window.removeEventListener("focus", focused);
      suspect(focus.focus(mono())); // Работа кончилась, пока фокуса не было.
      void flush();
    };
  }, [token, workId, active]);
}
