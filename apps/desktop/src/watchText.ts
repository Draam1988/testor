// Уходы, обрывы и косвенные признаки — словами. Род ученика неизвестен, поэтому без «ушёл» и «вернулась».
import type { Episode, InternetCheck, Watch } from "@testor/shared";
import { count } from "./text";

export const LEAVES: [string, string, string] = ["уход", "ухода", "уходов"];
export const GAPS: [string, string, string] = ["обрыв связи", "обрыва связи", "обрывов связи"];

export function duration(ms: number): string {
  const s = Math.floor(ms / 1000);
  if (s < 1) return "меньше 1 с";
  if (s < 60) return `${s} с`;
  const min = Math.floor(s / 60);
  return s % 60 ? `${min} мин ${s % 60} с` : `${min} мин`;
}

/** bad — интернет на телефоне, warn — происходит сейчас, plain — факт, muted — слабый или нейтральный признак. */
export type Tone = "bad" | "warn" | "plain" | "muted";
export interface Line { at: number; text: string; tone: Tone }

const longest = (ms: number, approximate: boolean) => `самый долгий ${approximate ? "не меньше " : ""}${duration(ms)}`;

function episodeText(e: Episode): string {
  const parts: string[] = [];
  if (e.hiddenMs === null) {
    parts.push("Не было связи", duration(e.offlineMs ?? 0));
  } else {
    const total = e.hiddenMaxMs === null ? duration(e.hiddenMs) : `от ${duration(e.hiddenMs)} до ${duration(e.hiddenMaxMs)}`;
    if (e.leaves > 1) parts.push(`${count(e.leaves, LEAVES)} со страницы`, `всего ${total}`, longest(e.longestMs, e.hiddenMaxMs !== null));
    else parts.push("Уход со страницы", total);
    if (e.questions.length) parts.push(`${e.questions.length > 1 ? "вопросы" : "вопрос"} ${e.questions.join(", ")}`);
    if (e.offlineMs !== null) parts.push(`не было связи ${duration(e.offlineMs)}`);
  }
  // Телефон замолчал со скрытой страницей: вернулся ли ученик, неизвестно.
  if (e.endedAt === null) parts.push(e.hiddenMs !== null && e.hiddenMaxMs !== null ? "возврат неизвестен" : "ещё длится");
  if (e.internet) parts.push("на телефоне есть интернет");
  if (e.clockWrong) parts.push("время телефона недостоверно");
  return parts.join(" · ");
}

/** Лента по времени. */
export function feed(w: Watch): Line[] {
  return [
    ...w.episodes.map((e): Line => ({ at: e.startedAt, text: episodeText(e), tone: e.internet ? "bad" : e.hiddenMs === null ? "muted" : "plain" })),
    ...w.internet.map((s): Line => ({ at: s.startedAt, text: `На телефоне есть интернет${s.ms >= 1000 ? ` · ${duration(s.ms)}` : ""}`, tone: "bad" })),
    ...w.blurs.map((s): Line => ({
      at: s.startedAt,
      text: `Возможно, окно поверх страницы · ${duration(s.ms)}${s.question === null ? "" : ` · вопрос ${s.question}`}`,
      tone: "muted",
    })),
    ...w.resets.map((r): Line => ({
      at: r.at,
      text: `Подпись сброшена · ${r.back === null ? "нового входа не было" : `новый вход через ${duration(r.back - r.at)}`}`,
      tone: "plain",
    })),
  ].sort((a, b) => a.at - b.at);
}

/** Строка под именем: что сейчас и сколько всего. `now` — часы программы; null — «сейчас» не показывать. */
export function summary(w: Watch, offline: boolean, now: number | null): Line[] {
  const lines: Line[] = [];
  const add = (text: string, tone: Tone) => lines.push({ at: now ?? 0, text, tone });
  if (now === null) {
    // Журнал сам не обновляется: «сейчас» в нём устарело бы.
  } else if (offline || w.offlineSince !== null) {
    const since = w.offlineSince === null ? "" : ` ${duration(now - w.offlineSince)}`;
    // Телефон молчит: скрыта ли страница сейчас, неизвестно.
    add(`Не на связи${since}${w.hiddenSince !== null ? " · перед этим страница была скрыта" : ""}`, "warn");
  } else if (w.hiddenSince !== null) {
    add(`Страница скрыта ${duration(now - w.hiddenSince)}`, "warn");
  }
  if (w.internet.length) add("На телефоне был интернет", "bad");
  const totals: string[] = [];
  if (w.leaves > 0) {
    totals.push(`${count(w.leaves, LEAVES)} · ${w.approximate ? "не меньше " : ""}${duration(w.hiddenMs)}`);
    if (w.leaves > 1) totals.push(longest(w.longestMs, w.approximate));
  }
  if (w.gaps > 0) totals.push(`${count(w.gaps, GAPS)} · ${duration(w.offlineMs)}`);
  if (totals.length) add(totals.join(" · "), "muted");
  if (w.full) add("Новые уходы не записываются", "warn");
  return lines;
}

/** Что стоит знать о полноте ленты. */
export function notes(w: Watch): string[] {
  const list: string[] = [];
  if (w.full) list.push("Событий слишком много: новые больше не записываются.");
  if (w.short > 0) list.push(`Коротких, меньше секунды: ${w.short} — перезагрузка страницы или переход между вкладками.`);
  if (w.networkMs > 0) list.push(`Сбой сети: связь пропала почти у всех сразу, всего ${duration(w.networkMs)}.`);
  return list;
}

export function internetText(c: InternetCheck): Line {
  const found = c.found > 0;
  return {
    at: 0,
    text: found
      ? `Интернет замечен у ${c.found} из ${c.of}`
      : c.confirmed
        ? `Интернет не замечен ни у кого из ${c.of}`
        : "Проверка интернета не подтверждена: она ещё ни разу не сработала",
    tone: found ? "bad" : "muted",
  };
}
