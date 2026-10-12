// История правок теста: отмена / повтор. Набор текста в одном поле объединяется в один шаг.

const LIMIT = 100;
/** Правки одного поля с паузой меньше этой — один шаг отмены. */
const GROUP_MS = 1000;

export interface PushOptions {
  /** Ключ поля (например, `${questionId}.text`); без ключа — всегда отдельный шаг. */
  group?: string;
  at?: number;
}

export class History<T> {
  private past: T[] = [];
  private future: T[] = [];
  private lastGroup: string | undefined;
  private lastAt = 0;

  constructor(private current: T) {}

  get value() {
    return this.current;
  }

  push(next: T, { group, at = Date.now() }: PushOptions = {}) {
    const merge = group !== undefined && group === this.lastGroup && at - this.lastAt < GROUP_MS;
    if (!merge) {
      this.past.push(this.current);
      if (this.past.length > LIMIT) this.past.shift();
    }
    this.current = next;
    this.future = [];
    this.lastGroup = group;
    this.lastAt = at;
  }

  /** Подменить текущее значение без шага истории (например, после сохранения файла). */
  replace(next: T) {
    this.current = next;
  }

  undo(): T | null {
    const prev = this.past.pop();
    if (prev === undefined) return null;
    this.future.push(this.current);
    this.current = prev;
    this.lastGroup = undefined;
    return prev;
  }

  redo(): T | null {
    const next = this.future.pop();
    if (next === undefined) return null;
    this.past.push(this.current);
    this.current = next;
    this.lastGroup = undefined;
    return next;
  }

  get canUndo() {
    return this.past.length > 0;
  }
  get canRedo() {
    return this.future.length > 0;
  }
}

/**
 * Если два значения различаются ровно одной строкой (в одном и том же месте) — путь к ней, иначе null.
 * По этому ключу набор текста в поле объединяется в один шаг отмены, не меняя код каждого редактора.
 */
export function singleStringChange(a: unknown, b: unknown): string | null {
  const diffs: string[] = [];
  let structural = false;
  const walk = (x: unknown, y: unknown, path: string) => {
    if (structural || diffs.length > 1) return;
    if (typeof x === "string" && typeof y === "string") {
      if (x !== y) diffs.push(path);
      return;
    }
    if (Array.isArray(x) && Array.isArray(y)) {
      if (x.length !== y.length) structural = true;
      else x.forEach((v, i) => walk(v, y[i], `${path}[${i}]`));
      return;
    }
    if (x && y && typeof x === "object" && typeof y === "object") {
      const kx = Object.keys(x as object);
      const ky = Object.keys(y as object);
      if (kx.length !== ky.length || kx.some((k) => !(k in (y as object)))) {
        structural = true;
        return;
      }
      for (const k of kx) walk((x as Record<string, unknown>)[k], (y as Record<string, unknown>)[k], `${path}.${k}`);
      return;
    }
    if (x !== y) structural = true;
  };
  walk(a, b, "");
  return !structural && diffs.length === 1 ? diffs[0] : null;
}
