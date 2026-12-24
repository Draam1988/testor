// Черновики работы с запретом перевыбора: выбрано, но «Ответить» не нажато. Учителю не уходят,
// но переживают перезагрузку страницы. Хранятся по подписи и работе — чужой черновик не откроется.
import type { Answers } from "./pending";

const PREFIX = "testor.drafts.v1.";
const draftsKey = (workId: string, token: string) => `${PREFIX}${encodeURIComponent(token)}.${encodeURIComponent(workId)}`;

/** Черновики этой работы. Черновики прошлых работ и подписей стираются — поэтому вызывается при открытии любой. */
export function loadDrafts(workId: string, token: string, storage?: Storage): Answers {
  const key = draftsKey(workId, token);
  try {
    for (const k of Object.keys(storage ?? {})) {
      if (k.startsWith(PREFIX) && k !== key) storage!.removeItem(k);
    }
    const value = JSON.parse(storage?.getItem(key) ?? "{}");
    return value && typeof value === "object" && !Array.isArray(value) ? value : {};
  } catch {
    return {};
  }
}

/**
 * Меняет только названные черновики: во второй вкладке могли выбрать свои.
 * Без хранилища (приватный режим) черновики живут только на экране.
 */
export function saveDrafts(workId: string, token: string, changed: Answers, storage?: Storage) {
  try {
    storage?.setItem(draftsKey(workId, token), JSON.stringify({ ...loadDrafts(workId, token, storage), ...changed }));
  } catch { /* нет места */ }
}
