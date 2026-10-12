import { useCallback, useEffect, useMemo, useState } from "react";
import { formatScore, type ReviewItem } from "@testor/shared";
import { reviewAnswer, reviewQueue } from "../api";
import { Icon } from "./Icon";
import { MathText } from "./MathText";

interface Props {
  workId: string;
  title?: string;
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

/** «Проверка»: развёрнутые ответы работы — по вопросам, ученики подряд; балл и комментарий. */
export function ReviewDialog({ workId, title, onClose }: Props) {
  const [items, setItems] = useState<ReviewItem[] | null>(null);
  const [index, setIndex] = useState(0);
  const [score, setScore] = useState("");
  const [comment, setComment] = useState("");
  const [error, setError] = useState<string | null>(null);

  const reload = useCallback(async (keepIndex?: number) => {
    try {
      const list = await reviewQueue(workId);
      setItems(list);
      if (keepIndex === undefined) {
        const firstOpen = list.findIndex((i) => !i.review);
        setIndex(firstOpen >= 0 ? firstOpen : 0);
      }
    } catch (e) {
      setError(String(e));
    }
  }, [workId]);

  useEffect(() => {
    reload();
  }, [reload]);

  const item = items?.[index];
  // Поля заполняются из сохранённой оценки при переходе к ответу.
  useEffect(() => {
    setScore(item?.review ? String(item.review.score).replace(".", ",") : "");
    setComment(item?.review?.comment ?? "");
    setError(null);
  }, [item?.participantId, item?.questionId, item?.review?.score, item?.review?.comment]);

  const done = useMemo(() => (items ?? []).filter((i) => i.review).length, [items]);
  const parsed = score.trim() === "" ? null : Number(score.replace(",", "."));
  const valid = item && parsed !== null && Number.isFinite(parsed) && parsed >= 0 && parsed <= item.points && Math.abs(parsed * 2 - Math.round(parsed * 2)) < 1e-9;

  const save = async (next: boolean) => {
    if (!item || !valid || parsed === null) return;
    try {
      await reviewAnswer(workId, item.participantId, item.questionId, parsed, comment.trim() || null);
      const list = await reviewQueue(workId);
      setItems(list);
      if (next) {
        const after = list.findIndex((i, n) => n > index && !i.review);
        const any = list.findIndex((i) => !i.review);
        setIndex(after >= 0 ? after : any >= 0 ? any : index);
      }
    } catch (e) {
      setError(String(e));
    }
  };

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  return (
    <div className="backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="sheet review-sheet" role="dialog" aria-label="Проверка">
        <div className="sheet-head">
          <h2>Проверка{title ? ` · ${title}` : ""}</h2>
          <span className="num muted">{items ? `Проверено ${done} из ${items.length}` : ""}</span>
          <button className="btn btn-icon" onClick={onClose} title="Закрыть (Esc)">
            <Icon name="x" />
          </button>
        </div>
        {items && items.length === 0 && <p className="empty-note">Развёрнутых ответов пока нет: ученики ещё не сдали работу.</p>}
        {items && items.length > 0 && (
          <div className="review-cols">
            <ul className="review-list">
              {items.map((i, n) => (
                <li key={`${i.participantId}-${i.questionId}`} className={n === index ? "on" : ""}>
                  <button onClick={() => setIndex(n)}>
                    <span className={i.review ? "ok-text" : "muted"}>{i.review ? "✓" : "•"}</span>
                    <span className="review-who">
                      В{i.number} · {i.name}
                    </span>
                    {i.review && <span className="num muted">{formatScore(i.review.score)}</span>}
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
                      value={score}
                      onChange={(e) => setScore(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") {
                          e.preventDefault();
                          save(true);
                        }
                      }}
                    />
                  </label>
                  <div className="review-quick">
                    {stepValues(item.points).map((v) => (
                      <button key={v} className={`btn ${parsed === v ? "btn-secondary" : "btn-ghost"}`} onClick={() => setScore(String(v))}>
                        {formatScore(v)}
                      </button>
                    ))}
                  </div>
                </div>
                <label className="meta-field">
                  <span className="label">Комментарий (увидит ученик)</span>
                  <textarea className="input" rows={2} value={comment} onChange={(e) => setComment(e.target.value)} />
                </label>
                {error && <p className="error-text">{error}</p>}
                <div className="review-actions">
                  <button className="btn btn-secondary" disabled={index === 0} onClick={() => setIndex(index - 1)}>
                    Назад
                  </button>
                  <button className="btn btn-secondary" disabled={index >= items.length - 1} onClick={() => setIndex(index + 1)}>
                    Дальше
                  </button>
                  <span style={{ flex: 1 }} />
                  <button className="btn btn-primary" disabled={!valid} onClick={() => save(true)}>
                    Сохранить и дальше
                  </button>
                </div>
              </div>
            )}
          </div>
        )}
        {error && !items && <p className="error-text">{error}</p>}
      </div>
    </div>
  );
}
