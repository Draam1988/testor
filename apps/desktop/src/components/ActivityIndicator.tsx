import type { Watch } from "@testor/shared";
import { feed, notes, summary, type Tone } from "../watchText";

const TITLE = "Уход со страницы, блокировка экрана или обрыв сами по себе не доказывают списывание. При обрыве связи сведения могут прийти позже.";
const TONE: Record<Tone, string> = { bad: "bad-text", warn: "warn-text", plain: "", muted: "muted" };
/** Больше в ленту не выводится: длиннее её никто не прочтёт. */
const SHOWN = 200;

/** Под именем ученика: что сейчас и сколько всего. */
export function ActivityIndicator({ watch, offline = false, live = true }: { watch?: Watch | null; offline?: boolean; live?: boolean }) {
  if (!watch) return null;
  return (
    <>
      {summary(watch, offline, live ? Date.now() : null).map((l) => (
        <span key={l.text} className={`activity-indicator ${TONE[l.tone]}`} title={TITLE}>
          {l.text}
        </span>
      ))}
    </>
  );
}

/** Лента эпизодов в работе ученика: новые сверху. */
export function ActivityFeed({ watch, offline }: { watch?: Watch | null; offline?: boolean }) {
  if (!watch) return null;
  const lines = feed(watch);
  return (
    <>
      <ActivityIndicator watch={watch} offline={offline} />
      {lines.length > SHOWN && <p className="small muted">Показаны последние {SHOWN} из {lines.length}.</p>}
      {lines.length > 0 && (
        <ol className="activity-feed">
          {lines.slice(-SHOWN).reverse().map((l, i) => (
            <li key={`${l.at}-${i}`} className={TONE[l.tone]}>
              <time className="num muted">{new Date(l.at).toLocaleTimeString("ru", { hour: "2-digit", minute: "2-digit", second: "2-digit" })}</time>
              <span>{l.text}</span>
            </li>
          ))}
        </ol>
      )}
      {notes(watch).map((n) => (
        <p key={n} className="small muted">{n}</p>
      ))}
    </>
  );
}
