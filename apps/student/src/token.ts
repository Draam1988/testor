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

/** Есть ли на телефоне неотправленные ответы (очередь WorkScreen в localStorage). */
export function hasPendingAnswers(): boolean {
  try {
    return Object.keys(localStorage).some((k) => k.startsWith("testor.pending.") && localStorage.getItem(k) !== "{}");
  } catch {
    return false;
  }
}
