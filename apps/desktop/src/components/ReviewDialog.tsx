import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { formatScore, type ReviewItem } from "@testor/shared";
import { reviewAnswer, reviewQueue } from "../api";
import { editMark, parseReviewScore, scoreText, type Mark, type Marks } from "../reviewScore";
import { useUnsaved } from "../unsaved";
import { useDialog } from "./Dialog";
import { Icon } from "./Icon";
import { LoadError } from "./LoadError";
import { MathText } from "./MathText";

interface Props {
  workId: string;
  title?: string;
  /** Балл сохранён: экран под окном перечитывает своё. */
  onSaved?: () => void;
  onClose: () => void;
}

const stepValues = (max: number) => {
  // До 6 кнопок быстрых значений: 0, половина, максимум и промежуточные целые.
  const set = new Set<number>([0]);
  for (let v = 1; v < max; v++) set.add(v);
  set.add(max);
  const all = [...set].sort((a, b) => a - b);
  return all.length <= 6 ? all : [];
};

const keyOf = (i: ReviewItem) => `${i.participantId}:${i.questionId}`;
const savedMark = (i: ReviewItem): Mark => ({ score: scoreText(i.review?.score), comment: i.review?.comment ?? "" });

/** «Проверка»: развёрнутые ответы работы — по вопросам, ученики подряд; балл и комментарий. */
export function ReviewDialog({ workId, title, onSaved, onClose }: Props) {
  const [items, setItems] = useState<ReviewItem[] | null>(null);
  // Открытый ответ — по ключу, а не по номеру: пока идёт проверка, сдают новые, и список сдвигается.
  const [current, setCurrent] = useState<string | null>(null);
  // Введённое, но не сохранённое, переживает переход к другому ответу.
  const [marks, setMarks] = useState<Marks>({});
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [dialog, ask] = useDialog();

  const load = useCallback(
    () =>
      reviewQueue(workId)
        .then((list) => {
          setItems(list);
          setLoadError(null);
          setCurrent((cur) => cur ?? ((list.find((i) => !i.review) ?? list[0]) && keyOf(list.find((i) => !i.review) ?? list[0])));
        })
        .catch((e) => setLoadError(String(e))),
    [workId],
  );
  useEffect(() => {
    load();
    const unlisten = listen("lesson-changed", load);
    return () => {
      unlisten.then((f) => f());
    };
  }, [load]);

  useUnsaved(Object.keys(marks).length > 0);

  const index = Math.max(0, items?.findIndex((i) => keyOf(i) === current) ?? 0);
  const item = items?.[index];
  const mark = item ? (marks[keyOf(item)] ?? savedMark(item)) : { score: "", comment: "" };
  const parsed = item ? parseReviewScore(mark.score, item.points) : null;
  const done = (items ?? []).filter((i) => i.review).length;

  const edit = (patch: Partial<Mark>) => item && setMarks((m) => editMark(m, keyOf(item), savedMark(item), patch));
  const goTo = (i: ReviewItem) => {
    setCurrent(keyOf(i));
    setError(null);
  };

  /** Сохраняет введённое по ответу. false — не вышло, введённое остаётся. */
  const store = async (i: ReviewItem, m: Mark) => {
    const score = parseReviewScore(m.score, i.points);
    if (score === null) return false;
    const comment = m.comment.trim() || null;
    try {
      await reviewAnswer(workId, i.participantId, i.questionId, score, comment);
    } catch (e) {
      setCurrent(keyOf(i));
      setError(String(e));
      return false;
    }
    const key = keyOf(i);
    setItems((list) => list && list.map((x) => (keyOf(x) === key ? { ...x, review: { score, comment, reviewedAt: Date.now() } } : x)));
    // Пока сохранялось, могли печатать дальше — новое не трогаем.
    setMarks((all) => (all[key] === m ? Object.fromEntries(Object.entries(all).filter(([k]) => k !== key)) : all));
    onSaved?.();
    return true;
  };

  const save = async () => {
    if (!item || !items || busy || dialog) return;
    setBusy(true);
    setError(null);
    if (await store(item, mark)) {
      const open = (i: ReviewItem) => !i.review && keyOf(i) !== keyOf(item);
      const next = items.slice(index + 1).find(open) ?? items.find(open);
      // Пока сохранялось, учитель мог сам перейти к другому ответу.
      if (next) setCurrent((cur) => (cur === keyOf(item) ? keyOf(next) : cur));
      load();
    }
    setBusy(false);
  };

  const close = async () => {
    const unsaved = (items ?? []).filter((i) => marks[keyOf(i)]);
    if (busy) return;
    if (!unsaved.length) return onClose();
    const ready = unsaved.every((i) => parseReviewScore(marks[keyOf(i)].score, i.points) !== null);
    const choice = await ask({
      title: "Закрыть проверку?",
      text: `Введено, но не сохранено: ${unsaved.map((i) => `${i.name}, вопрос ${i.number}`).join("; ")}.${ready ? "" : " Без верного балла комментарий не сохранить."}`,
      buttons: [
        { id: "back", label: "Вернуться" },
        { id: "discard", label: "Не сохранять", kind: "danger" },
        ...(ready ? [{ id: "save", label: "Сохранить", kind: "primary" as const }] : []),
      ],
    });
    if (choice === "discard") return onClose();
    if (choice !== "save") return;
    setBusy(true);
    for (const i of unsaved)
      if (!(await store(i, marks[keyOf(i)]))) {
        setBusy(false);
        return;
      }
    onClose();
  };

  const closeRef = useRef(close);
  closeRef.current = close;
  const asking = useRef(false);
  asking.current = !!dialog;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !asking.current) closeRef.current();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  return (
    <div className="backdrop" onMouseDown={(e) => e.target === e.currentTarget && close()}>
      <div className="sheet review-sheet" role="dialog" aria-label="Проверка">
        <div className="sheet-head">
          <h2>Проверка{title ? ` · ${title}` : ""}</h2>
          <span className="num muted">{items ? `Проверено ${done} из ${items.length}` : ""}</span>
          <button className="btn btn-icon" onClick={close} title="Закрыть (Esc)">
            <Icon name="x" />
          </button>
        </div>
        <LoadError error={loadError} onRetry={load} stale={items !== null} />
        {items && items.length === 0 && <p className="empty-note">Развёрнутых ответов пока нет: ученики ещё не сдали работу.</p>}
        {items && items.length > 0 && (
          <div className="review-cols">
            <ul className="review-list">
              {items.map((i, n) => (
                <li key={keyOf(i)} className={n === index ? "on" : ""}>
                  <button onClick={() => goTo(i)}>
                    <span className={i.review ? "ok-text" : "muted"}>{i.review ? "✓" : "•"}</span>
                    <span className="review-who">
                      В{i.number} · {i.name}
                    </span>
                    {marks[keyOf(i)] ? (
                      <span className="small warn-text">не сохранено</span>
                    ) : (
                      i.review && <span className="num muted">{formatScore(i.review.score)}</span>
                    )}
                  </button>
                </li>
              ))}
            </ul>
            {item && (
              <div className="review-main">
                <div className="kicker">
                  Вопрос {item.number} · {item.name}
                </div>
                <div className="review-question">
                  <MathText text={item.questionText} />
                </div>
                <div className="review-answer">{item.answer}</div>
                <div className="review-score">
                  <label className="meta-field">
                    <span className="label">Балл из {formatScore(item.points)}</span>
                    <input
                      className="input short num"
                      autoFocus
                      inputMode="decimal"
                      value={mark.score}
                      onChange={(e) => edit({ score: e.target.value })}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") {
                          e.preventDefault();
                          save();
                        }
                      }}
                    />
                  </label>
                  <div className="review-quick">
                    {stepValues(item.points).map((v) => (
                      <button key={v} className={`btn ${parsed === v ? "btn-secondary" : "btn-ghost"}`} onClick={() => edit({ score: scoreText(v) })}>
                        {formatScore(v)}
                      </button>
                    ))}
                  </div>
                </div>
                <label className="meta-field">
                  <span className="label">Комментарий (увидит ученик)</span>
                  <textarea className="input" rows={2} maxLength={1000} value={mark.comment} onChange={(e) => edit({ comment: e.target.value })} />
                </label>
                {error && <p className="error-text">{error}</p>}
                <div className="review-actions">
                  <button className="btn btn-secondary" disabled={index === 0} onClick={() => goTo(items[index - 1])}>
                    Назад
                  </button>
                  <button className="btn btn-secondary" disabled={index >= items.length - 1} onClick={() => goTo(items[index + 1])}>
                    Дальше
                  </button>
                  <span style={{ flex: 1 }} />
                  <button className="btn btn-primary" disabled={parsed === null || busy} onClick={save}>
                    Сохранить и дальше
                  </button>
                </div>
              </div>
            )}
          </div>
        )}
      </div>
      {dialog}
    </div>
  );
}
