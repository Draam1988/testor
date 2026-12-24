import { useEffect } from "preact/hooks";

const EVERY_MS = 15_000;
const TIMEOUT_MS = 4_000;

/** Адрес запроса каждый раз новый: ответ из кеша дал бы ложную тревогу. О телефоне и ученике в нём ничего нет. */
export const probeAddress = (url: string) => `${url}${url.includes("?") ? "&" : "?"}n=${Math.random().toString(36).slice(2)}`;

/** Следующий запрос — через 12–18 с: телефоны класса не должны стучаться разом. */
export const probeDelay = (random = Math.random()) => Math.round(EVERY_MS * (0.8 + 0.4 * random));

/** После возврата — ещё две проверки подряд: мобильной сети нужно время подняться. */
const AFTER_RETURN_MS = [3_000, 4_000];

async function reachable(url: string, controller: AbortController) {
  const timeout = setTimeout(() => controller.abort(), TIMEOUT_MS);
  try {
    await fetch(probeAddress(url), { mode: "no-cors", credentials: "omit", referrerPolicy: "no-referrer", cache: "no-store", signal: controller.signal });
    controller.abort(); // Сайт ответил — сама страница не нужна: трафик у ученика свой.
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
    let current: AbortController | null = null;
    let soon: number[] = [];
    const check = async () => {
      clearTimeout(timer);
      // Прежний запрос мог начаться ещё до ухода и ждать впустую: он прерывается и ничего не сообщает.
      current?.abort();
      const mine = (current = new AbortController());
      if (document.visibilityState === "visible") {
        const found = await reachable(url, mine);
        if (current !== mine) return;
        if (alive) report(found);
      }
      if (alive) timer = setTimeout(check, soon.shift() ?? probeDelay());
    };
    // Сразу после возврата: интернет включают ради ухода.
    const back = () => {
      if (document.visibilityState !== "visible") return;
      soon = [...AFTER_RETURN_MS];
      void check();
    };
    document.addEventListener("visibilitychange", back);
    window.addEventListener("pageshow", back);
    void check();
    return () => {
      alive = false;
      clearTimeout(timer);
      current?.abort();
      document.removeEventListener("visibilitychange", back);
      window.removeEventListener("pageshow", back);
    };
  }, [url, active]);
}
