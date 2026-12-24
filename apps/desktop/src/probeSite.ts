import { INTERNET_PROBE_URL } from "@testor/shared";

const KEY = "testor.probeSite";

/** Сайт, который вписал учитель, — как он его написал. */
export function loadProbeSite(): string {
  try {
    return localStorage.getItem(KEY) || new URL(INTERNET_PROBE_URL).host;
  } catch {
    return new URL(INTERNET_PROBE_URL).host;
  }
}

export function saveProbeSite(text: string) {
  try {
    localStorage.setItem(KEY, text.trim());
  } catch {
    /* не страшно */
  }
}

/**
 * Адрес для телефонов из того, что вписал учитель: «vk.ru», «https://school.ru/ping».
 * null — не годится. Только HTTPS (ответ по HTTP может подменить роутер) и только имя сайта:
 * адрес вида 192.168.0.1 ответил бы и без интернета.
 */
export function probeUrlOf(text: string): string | null {
  const typed = text.trim();
  if (!typed || /\s/.test(typed)) return null;
  let url: URL;
  try {
    url = new URL(/^[a-z][a-z\d+.-]*:\/\//i.test(typed) ? typed : `https://${typed}`);
  } catch {
    return null;
  }
  const local = /(^|\.)(localhost|local|lan|home|internal|test)$/i;
  if (url.protocol !== "https:" || url.username || url.password) return null;
  if (!/\.[a-z][a-z\d-]*[a-z\d]$/i.test(url.hostname) || local.test(url.hostname)) return null;
  url.hash = "";
  // Значок сайта вместо главной страницы: она большая, а запрос уходит каждые 15 секунд.
  if (url.pathname === "/" && !url.search) url.pathname = "/favicon.ico";
  return url.href;
}
