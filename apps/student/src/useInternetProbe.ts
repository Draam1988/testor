import { useEffect } from "preact/hooks";

const EVERY_MS = 15_000;
const TIMEOUT_MS = 4_000;

/** Адрес запроса каждый раз новый: ответ из кеша дал бы ложную тревогу. О телефоне и ученике в нём ничего нет. */
export const probeAddress = (url: string) => `${url}${url.includes("?") ? "&" : "?"}n=${Math.random().toString(36).slice(2)}`;

/** Следующий запрос — через 12–18 с: телефоны класса не должны стучаться разом. */
export const probeDelay = (random = Math.random()) => Math.round(EVERY_MS * (0.8 + 0.4 * random));

async function reachable(url: string) {
  const controller = new AbortController();
  const timeout = setTimeout(() => controller.abort(), TIMEOUT_MS);
  try {
    await fetch(probeAddress(url), { mode: "no-cors", credentials: "omit", referrerPolicy: "no-referrer", cache: "no-store", signal: controller.signal });
    return true;
  } catch {
    return false;
  } finally { clearTimeout(timeout); }
}

/**
 * Есть ли у телефона интернет: в тестовой сети его нет, значит удачный запрос — другой канал.
 * Неудача не значит ничего. Только HTTPS: ответ по HTTP может подменить роутер.
 */
export function useInternetProbe(url: string | null, active: boolean, report: (found: boolean) => void) {
  useEffect(() => {
    if (!active || !url?.startsWith("https://")) return;
    let alive = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let running = false;
    const check = async () => {
      clearTimeout(timer);
      if (running) return;
      running = true;
      if (document.visibilityState === "visible") {
        const found = await reachable(url);
        if (alive) report(found);
      }
      running = false;
      if (alive) timer = setTimeout(check, probeDelay());
    };
    // Сразу после возврата: интернет включают ради ухода.
    const back = () => { if (document.visibilityState === "visible") void check(); };
    document.addEventListener("visibilitychange", back);
    window.addEventListener("pageshow", back);
    void check();
    return () => {
      alive = false;
      clearTimeout(timer);
      document.removeEventListener("visibilitychange", back);
      window.removeEventListener("pageshow", back);
    };
  }, [url, active]);
}
