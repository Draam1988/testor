/** Загрузка страницы, её монотонный счётчик и вопрос на экране: по ним сервер не зависит от часов телефона. */
export interface PageMoment { load: string; mono: number; question?: string }
export interface VisibilityEvent extends Partial<PageMoment> { id: string; at: number; hidden: boolean }
interface State { events: VisibilityEvent[]; lastHidden?: boolean; lastLoad?: string; lastAt: number }
type Store = Pick<Storage, "getItem" | "setItem">;
const PREFIX = "testor.visibility.v1.";
const keyPart = (value: string) => encodeURIComponent(value).replace(/\./g, "%2E");

/** Pending events retain their original identity even after the current lesson ends. */
export function storedVisibilityQueues(storage?: Store) {
  const queues: { token: string; workId: string; queue: VisibilityQueue }[] = [];
  for (const key of Object.keys(storage ?? {})) {
    if (!key.startsWith(PREFIX)) continue;
    try {
      const parts = key.slice(PREFIX.length).split(".");
      if (parts.length !== 2) continue;
      const [token, workId] = parts.map(decodeURIComponent);
      if (!token || !workId) continue;
      const queue = new VisibilityQueue(token, workId, storage);
      if (queue.batch().length) queues.push({ token, workId, queue });
    } catch { /* ignore malformed storage keys */ }
  }
  return queues;
}
/** Durable events belonging to exactly one participant and work. */
export class VisibilityQueue {
  private state: State = { events: [], lastAt: 0 };
  private key: string;
  private acknowledged = new Set<string>();
  constructor(token: string, workId: string, private storage?: Store) {
    this.key = `${PREFIX}${keyPart(token)}.${keyPart(workId)}`;
    this.read();
  }
  private read() {
    try {
      const raw = JSON.parse(this.storage?.getItem(this.key) ?? "null");
      if (raw && Array.isArray(raw.events) && Number.isFinite(raw.lastAt)) {
        const valid = (e: VisibilityEvent) => e && typeof e.id === "string" && Number.isFinite(e.at) && typeof e.hidden === "boolean";
        const merged = new Map<string, VisibilityEvent>();
        for (const e of [...raw.events, ...this.state.events]) if (valid(e) && !this.acknowledged.has(e.id)) merged.set(e.id, e);
        const latest = raw.lastAt > this.state.lastAt ? raw : this.state;
        this.state = { events: [...merged.values()].sort((a, b) => a.at - b.at), lastAt: latest.lastAt, lastHidden: latest.lastHidden, lastLoad: latest.lastLoad };
      }
    } catch { /* memory fallback */ }
  }
  private persist() { try { this.storage?.setItem(this.key, JSON.stringify(this.state)); } catch { /* memory fallback */ } }
  record(hidden: boolean, now: number, page?: PageMoment) {
    this.read();
    // У другой вкладки своё состояние: сервер сам решает, какую из них ученик видит.
    if (this.state.lastHidden === hidden && this.state.lastLoad === page?.load) return;
    const next = Math.max(Math.round(now), this.state.lastAt + 1);
    // Порядок событий сервер берёт из счётчика страницы, поэтому время — как есть: после перевода
    // часов назад «на 1 мс позже прежнего» было бы неправдой. Без счётчика порядок держит время.
    const at = page ? Math.max(0, Math.round(now)) : next;
    this.state.events.push({ id: `${at}-${Math.random().toString(36).slice(2)}`, at, hidden, ...page });
    this.state.lastAt = next;
    this.state.lastHidden = hidden;
    this.state.lastLoad = page?.load;
    this.persist();
  }
  /** Страница видна, а последней скрылась другая вкладка: ученик работает здесь. */
  reclaim(now: number, page: PageMoment) {
    this.read();
    if (this.state.lastHidden === true && this.state.lastLoad !== page.load) this.record(false, now, page);
  }
  batch() { this.read(); return this.state.events.slice(0, 100); }
  acknowledge(ids: string[]) {
    this.read();
    for (const id of ids) this.acknowledged.add(id);
    this.state.events = this.state.events.filter(e => !this.acknowledged.has(e.id));
    this.persist();
  }
}

/**
 * Отправляет очередь пакетами; `send` возвращает код ответа сервера.
 * Пакет, отклонённый целиком, разбирается по одному: негодное событие отбрасывается, остальные доходят.
 */
export async function drainQueue(queue: VisibilityQueue, send: (events: VisibilityEvent[]) => Promise<number>) {
  let size = 100;
  while (true) {
    const events = queue.batch().slice(0, size);
    if (!events.length) return;
    const status = await send(events);
    const refused = status === 400 || status === 409 || status === 422;
    if (refused && events.length > 1) {
      size = 1;
      continue;
    }
    // 401, 403, 404: работы или подписи больше нет, принять события некому.
    const done = (status >= 200 && status < 300) || refused || status === 401 || status === 403 || status === 404;
    if (!done) return;
    queue.acknowledge(events.map((e) => e.id));
    if (refused) size = 100;
  }
}
