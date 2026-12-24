import { codeFromAddress } from "@testor/shared";
import { storedPending } from "./pending";

// Токен телефона в уроке. localStorage может быть недоступен (приватный режим) —
// тогда токен живёт только в памяти до перезагрузки страницы.
const KEY = "testor.token";
let memory: string | null = null;

export function loadToken(): string | null {
  try {
    return localStorage.getItem(KEY) ?? memory;
  } catch {
    return memory;
  }
}

export function saveToken(token: string | null) {
  memory = token;
  try {
    if (token) localStorage.setItem(KEY, token);
    else localStorage.removeItem(KEY);
  } catch {
    /* приватный режим — остаёмся на памяти */
  }
}

// Отметка «ученик был в уроке» — чтобы после завершения (и перезагрузки страницы)
// показать «Урок завершён», а не «Урок ещё не начался».
const WAS_KEY = "testor.wasInLesson";
let wasMemory = false;

export function loadWasInLesson(): boolean {
  try {
    return localStorage.getItem(WAS_KEY) === "1" || wasMemory;
  } catch {
    return wasMemory;
  }
}

export function saveWasInLesson(value: boolean) {
  wasMemory = value;
  try {
    if (value) localStorage.setItem(WAS_KEY, "1");
    else localStorage.removeItem(WAS_KEY);
  } catch {
    /* приватный режим */
  }
}

/** localStorage или undefined, если браузер его не даёт. */
export function safeStorage(): Storage | undefined {
  try {
    return localStorage;
  } catch {
    return undefined;
  }
}

/** Есть ли неотправленные ответы у нынешней подписи (чужие и старые очереди не считаются). */
export function hasPendingAnswers(): boolean {
  const token = loadToken();
  return storedPending(safeStorage()).some((q) => q.token === token);
}

// Код урока из адреса: http://ip:port/K7QX2 (или ?k=K7QX2). Запоминается — после перезагрузки
// страницы без кода в адресе (например, из истории браузера) он всё равно отправится.
const CODE_KEY = "testor.code";

/** Код, по которому страницу открыли сейчас, без запомненного. */
export const addressCode = (): string | null => codeFromAddress(location.pathname, location.search);

export function loadCode(): string | null {
  const fromUrl = addressCode();
  try {
    if (fromUrl) localStorage.setItem(CODE_KEY, fromUrl);
    return fromUrl ?? localStorage.getItem(CODE_KEY);
  } catch {
    return fromUrl;
  }
}
