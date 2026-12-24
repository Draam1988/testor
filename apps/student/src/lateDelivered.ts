// Что уже дошло до учителя после конца работы — чтобы ученик узнал об этом и после перезагрузки
// страницы, и когда уже идёт следующий урок.
const KEY = "testor.late.v1";
/** Дольше суток напоминать незачем. */
const KEEP_MS = 24 * 3600_000;

type Entry = { n: number; at: number };
let memory: Record<string, Entry> = {};

function read(now: number, storage?: Pick<Storage, "getItem">): Record<string, Entry> {
  let all: Record<string, Entry> = { ...memory };
  try {
    all = { ...JSON.parse(storage?.getItem(KEY) ?? "{}"), ...memory };
  } catch { /* недоступно или испорчено */ }
  return Object.fromEntries(Object.entries(all).filter(([, e]) => e && e.n > 0 && now - e.at < KEEP_MS));
}

/** Работа → сколько её ответов пришло после конца. */
export function loadDelivered(now: number, storage?: Pick<Storage, "getItem">): Record<string, number> {
  return Object.fromEntries(Object.entries(read(now, storage)).map(([id, e]) => [id, e.n]));
}

export function saveDelivered(workId: string, n: number, now: number, storage?: Pick<Storage, "getItem" | "setItem">) {
  memory = { ...read(now, storage), [workId]: { n, at: now } };
  try {
    storage?.setItem(KEY, JSON.stringify(memory));
  } catch { /* останется в памяти до закрытия страницы */ }
}
