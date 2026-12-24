// Состояние урока для телефона: загрузка с сервера + WebSocket с переподключением.
import { useCallback, useEffect, useRef, useState } from "preact/hooks";
import type { StudentState } from "@testor/shared";
import { ApiError, getState, wakeShown } from "./api";
import { addressCode, loadCode, loadToken, saveToken } from "./token";

/** Код урока из адреса страницы — один раз при загрузке. */
export const lessonCode = loadCode();

/**
 * Подписанный ученик показывает код один раз — тот, с которым открыл страницу: по QR работы ему её выдадут.
 * Повторять нельзя: QR, случайно открытый посреди работы, сработал бы сам, когда она кончится.
 */
let scanned = addressCode();

const RETRY_MIN_MS = 1000;
const RETRY_MAX_MS = 5000;
/** Пока WebSocket не подключён (старый браузер, прокси), состояние опрашивается так часто. */
const POLL_MS = 3000;
/** Пропавшую сеть открытое соединение само не замечает — изредка проверяем обычным запросом. */
const CHECK_MS = 20_000;

const working = (s: StudentState | null) => !!s?.work?.active && s.work.myStatus !== "submitted" && s.work.myStatus !== "closed";

/** «Проснись!»: номер у ученика и ключ, отличающий его от напоминаний прежней подписи. */
export interface Wake { key: string; number: number }

export function useRoom() {
  const [state, setState] = useState<StudentState | null>(null);
  const [token, setTokenState] = useState<string | null>(loadToken);
  const [wsOpen, setWsOpen] = useState(false);
  /** Номер подключения: программу могли перезапустить между двумя. */
  const [connection, setConnection] = useState(0);
  const [revision, setRevision] = useState(0);
  const [loadError, setLoadError] = useState<string | null>(null);
  // «Время программы − время телефона»: часы телефона могут спешить или отставать.
  const [clockOffset, setClockOffset] = useState(0);
  const refreshId = useRef(0);
  /** Последний удавшийся запрос: неудача более раннего уже не важна. */
  const succeeded = useRef(0);
  /** Запросов без ответа: на медленной сети опрос ждёт, иначе ни один ответ не окажется последним. */
  const pending = useRef(0);
  const dropSocket = useRef<() => void>(() => {});
  const tokenRef = useRef(token);
  tokenRef.current = token;
  // Свежее состояние для обработчика WebSocket без перезапуска соединения.
  const stateRef = useRef<StudentState | null>(null);
  stateRef.current = state;
  // «Проснись!» от учителя: смена ключа показывает оверлей. Номер приходит в состоянии, поэтому
  // напоминание, отправленное без связи, дождётся её.
  const [wake, setWake] = useState<Wake | null>(null);
  /** Уже показанное: пока программа о нём не узнала, она присылает его снова. */
  const shownWake = useRef("");
  const wakeSeen = useCallback((w: Wake) => {
    shownWake.current = w.key;
    if (tokenRef.current) wakeShown(tokenRef.current, w.number).catch(() => {});
  }, []);

  const setToken = useCallback((t: string | null) => {
    saveToken(t);
    tokenRef.current = t;
    setTokenState(t);
  }, []);

  const refresh = useCallback(async () => {
    const id = ++refreshId.current;
    const sentWith = tokenRef.current;
    const sentAt = Date.now();
    pending.current++;
    try {
      const s = await getState(sentWith, sentWith ? scanned : lessonCode);
      if (sentWith && s.me) scanned = null;
      if (id !== refreshId.current || sentWith !== tokenRef.current) return;
      // Середина запроса — лучшая оценка момента, когда сервер прочитал часы.
      setClockOffset(s.serverNow - Math.round((sentAt + Date.now()) / 2));
      // Пока шёл запрос, ученик подписался или его сбросили — ответ устарел.
      if (sentWith !== tokenRef.current) return;
      // Токен больше не действует (урок завершён или учитель сбросил подпись).
      if (sentWith && !s.me) setToken(null);
      // Подпись погасла, а код с запросом не ушёл: «нужен код» — не ответ, следующий запрос пойдёт с кодом.
      if (sentWith && s.needCode && lessonCode) return;
      setState(s);
      const next = s.me?.wake ? { key: `${s.me.participantId}:${s.me.wake}`, number: s.me.wake } : null;
      if (next && next.key === shownWake.current) wakeSeen(next);
      // Урок или работа кончились, подпись сброшена: отложенное «Проснись!» больше не нужно.
      const over = !s.me || (working(stateRef.current) && !working(s));
      setWake((now) => {
        if (next && next.key !== shownWake.current) return now?.key === next.key ? now : next;
        // Программа о показе уже знает, а оверлей ещё на экране — он исчезнет сам.
        return !over && now?.key === shownWake.current ? now : null;
      });
      setRevision((n) => n + 1);
      setLoadError(null);
      succeeded.current = id;
    } catch (e) {
      // Опрос идёт чаще, чем истекает запрос: ждать неудачи именно последнего — никогда не заметить молчащую сеть.
      if (id > succeeded.current && sentWith === tokenRef.current) setLoadError(e instanceof Error ? e.message : String(e));
      // Программа не ответила вовсе: «открытое» соединение, скорее всего, тоже мертво.
      if (e instanceof ApiError && e.status === 0) dropSocket.current();
    } finally {
      pending.current--;
    }
  }, [setToken, wakeSeen]);

  // WebSocket: переподключается при смене токена и после обрывов.
  useEffect(() => {
    let ws: WebSocket | null = null;
    let retryTimer = 0;
    let retryDelay = RETRY_MIN_MS;
    let stopped = false;
    // Отложенное перечитывание после событий WebSocket (один на пачку событий).
    let refreshTimer = 0;

    const connect = () => {
      if (stopped) return;
      const proto = location.protocol === "https:" ? "wss" : "ws";
      const query = token ? `?token=${encodeURIComponent(token)}` : "";
      ws = new WebSocket(`${proto}://${location.host}/ws${query}`);
      ws.onopen = () => {
        retryDelay = RETRY_MIN_MS;
        setWsOpen(true);
        setConnection((n) => n + 1);
        refresh();
      };
      // Любое событие (урок начат/завершён, ученика сбросили…) — перечитываем состояние:
      // сервер сам скажет, что теперь показывать. Если нас сбросили, me станет null.
      // События приходят пачками (вход класса, сброс учеников, результаты всем) —
      // перечитываем один раз на пачку, с небольшой случайной задержкой,
      // чтобы 30–40 телефонов не поднимали волну запросов в одну и ту же миллисекунду.
      const scheduleRefresh = () => {
        if (refreshTimer) return;
        refreshTimer = window.setTimeout(() => {
          refreshTimer = 0;
          refresh();
        }, 150 + Math.random() * 300);
      };
      ws.onmessage = (msg) => {
        try {
          const ev = JSON.parse(String(msg.data));
          if (ev?.type === "wake_up") {
            // «Проснись!» адресный: показывает только тот, чей participantId совпал.
            // Своё имя ещё не пришло — спросить: программа ответит только за этого ученика.
            const mine = stateRef.current?.me?.participantId;
            if (!ev.participantId || (mine ? ev.participantId === mine : tokenRef.current)) refresh();
            return;
          }
        } catch {
          /* не событие — просто перечитаем */
        }
        scheduleRefresh();
      };
      ws.onclose = closed;
    };
    const closed = () => {
      setWsOpen(false);
      if (stopped) return;
      retryTimer = window.setTimeout(connect, retryDelay);
      retryDelay = Math.min(retryDelay * 2, RETRY_MAX_MS);
    };
    // Закрытия мёртвого соединения браузер может ждать долго — не ждём.
    dropSocket.current = () => {
      if (ws?.readyState !== WebSocket.OPEN) return;
      ws.onclose = ws.onmessage = null;
      ws.close();
      closed();
    };

    // Телефон проснулся — сразу переподключаемся, не дожидаясь таймера.
    const onVisible = () => {
      if (document.visibilityState !== "visible") return;
      if (!ws || ws.readyState === WebSocket.CLOSED || ws.readyState === WebSocket.CLOSING) {
        clearTimeout(retryTimer);
        retryDelay = RETRY_MIN_MS;
        connect();
      } else {
        refresh();
      }
    };

    connect();
    document.addEventListener("visibilitychange", onVisible);
    return () => {
      stopped = true;
      dropSocket.current = () => {};
      clearTimeout(retryTimer);
      clearTimeout(refreshTimer);
      document.removeEventListener("visibilitychange", onVisible);
      ws?.close();
    };
  }, [token, refresh]);

  // Загрузка сразу при открытии и после подписи/сброса (смены токена), не дожидаясь WebSocket.
  useEffect(() => {
    refresh();
  }, [token, refresh]);

  // Запасной путь: без WebSocket опрашиваем сервер. Заодно сервер видит, что ученик на связи.
  useEffect(() => {
    const timer = window.setInterval(() => {
      if (document.visibilityState === "visible" && pending.current === 0) refresh();
    }, wsOpen ? CHECK_MS : POLL_MS);
    return () => clearInterval(timer);
  }, [wsOpen, refresh]);

  const online = wsOpen || (state !== null && loadError === null);
  return { state, online, loadError, refresh, setToken, token, clockOffset, revision, wake, wakeSeen, connection };
}
