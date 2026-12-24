/** Страница видна, но фокус у чужого окна: слабый признак, в счёт уходов не входит. */
export interface FocusLoss { id: string; mono: number; ms: number }

/** Короче — случайное касание системной кнопки, шторки. */
const MIN_MS = 1_000;
/** Как часто сообщать, что фокуса всё ещё нет. */
const REPEAT_MS = 5_000;

/** Клавиатура и системный список выбора забирают фокус сами — судить не о чем. */
export const takesFocus = (el: Element | null) => !!el && /^(INPUT|TEXTAREA|SELECT)$/.test(el.tagName);

export class FocusWatch {
  private lost: FocusLoss | null = null;
  private told = 0;

  blur(mono: number, field: boolean) {
    if (this.lost || field) return;
    this.lost = { id: `f${mono}-${Math.random().toString(36).slice(2)}`, mono, ms: 0 };
    this.told = 0;
  }
  /** Страница скрылась: это уже уход, его запишет другой признак. */
  hidden() { this.lost = null; }
  /** Что сообщить серверу сейчас; повтор с тем же id уточняет длительность. */
  tick(mono: number): FocusLoss | null {
    if (!this.lost) return null;
    const ms = mono - this.lost.mono;
    if (ms < MIN_MS || (this.told > 0 && ms - this.told < REPEAT_MS)) return null;
    this.told = ms;
    return { ...this.lost, ms };
  }
  focus(mono: number): FocusLoss | null {
    const lost = this.lost;
    this.lost = null;
    if (!lost || mono - lost.mono < MIN_MS) return null;
    return { ...lost, ms: mono - lost.mono };
  }
}
