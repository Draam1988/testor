import { ActivityIndicator } from "./ActivityIndicator";
import { useEffect, useState } from "react";
import { formatScore, reviewLines, type AttemptReport } from "@testor/shared";
import { attemptDetail, reviewAnswer } from "../api";
import { useAssetUrl } from "../serverUrl";
import { count, POINTS } from "../text";
import { Icon } from "./Icon";
import { MathText } from "./MathText";

const STATUS: Record<AttemptReport["status"], string> = {
  in_progress: "ещё отвечает",
  submitted: "сдано",
  closed: "закрыто по времени или учителем",
};

/** T14: работа ученика по вопросам с правильными ответами — панель справа, класс остаётся виден. */
export function AttemptDetail({
  workId,
  participantId,
  onClose,
}: {
  workId: string;
  participantId: string;
  onClose: () => void;
}) {
  const [report, setReport] = useState<AttemptReport | null>(null);
  const [error, setError] = useState<string | null>(null);
  const assetUrl = useAssetUrl();

  const load = () =>
    attemptDetail(workId, participantId)
      .then(setReport)
      .catch((e) => setError(String(e)));

  useEffect(() => {
    load();
  }, [workId, participantId]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  return (
    <>
      <div className="side-backdrop" onClick={onClose} />
      <aside className="side-panel" role="dialog" aria-label="Работа ученика">
        {error && <div className="alert">{error}</div>}
        {report && (
          <>
            <div className="panel-head">
              <div className="title-block">
                <div className="kicker">
                  {report.title}{report.variant ? ` · ${report.variant}` : ""} · {STATUS[report.status]}
                </div>
                <h2 className="panel-title">{report.name}</h2>
              </div>
              <button className="btn btn-ghost ink btn-icon" onClick={onClose} title="Закрыть (Esc)">
                <Icon name="x" />
              </button>
            </div>
            <div className="panel-score">
              {report.status !== "in_progress" && <span className={`grade xl g${report.grade}`}>{report.grade}</span>}
              <span className="num">
                {formatScore(report.score)} / {count(report.maxScore, POINTS)} · {Math.round(report.percent)}%
              </span>
            </div>
            <div className="panel-activity">
              <ActivityIndicator activity={report.activity} />
              {report.warnings > 0 && (
                <span className="activity-indicator warn-text" title="Сколько раз учитель напоминал ученику («Проснись!») за этот урок">
                  Напоминаний учителя: {report.warnings}
                </span>
              )}
              <p className="small muted">Скрытие страницы не доказывает списывание. При потере связи события могут поступить с задержкой.</p>
            </div>
            {report.questions.map((q) => (
              <div key={q.id} className="panel-q">
                <div className="panel-q-head">
                  <span className={q.isCorrect ? "ok-text" : "bad-text"}>
                    <Icon name={q.isCorrect ? "check" : "x"} stroke={1.8} />
                  </span>
                  <span className="kicker" style={{ color: "var(--n700)" }}>
                    Вопрос {q.number}
                  </span>
                  <span className="num muted" style={{ marginLeft: "auto" }}>
                    {formatScore(q.earned)} / {formatScore(q.points)}
                    {!q.answered && " · без ответа"}
                  </span>
                </div>
                {q.text && <div className="panel-q-text"><MathText text={q.text} /></div>}
                {q.imageId && assetUrl && <img className="panel-img" src={assetUrl(report.workId, q.imageId)} alt="" />}
                {q.type === "essay" && q.answered && report.status !== "in_progress" && (
                  <EssayMark
                    key={`${q.id}-${q.review?.score ?? "none"}`}
                    max={q.points}
                    score={q.review?.score ?? null}
                    comment={q.review?.comment ?? ""}
                    onSave={async (score, comment) => {
                      try {
                        await reviewAnswer(workId, participantId, q.id, score, comment || null);
                        await load();
                      } catch (e) {
                        setError(String(e));
                      }
                    }}
                  />
                )}
                {reviewLines(q).map((line, i) => (
                  <div key={i} className={`panel-opt ${line.state === "right" ? "ok-text" : line.state === "wrong" ? "bad-text" : "muted"}`}>
                    <span className={line.note?.startsWith("ваш") || line.state === "wrong" ? "ring filled" : "ring"} />
                    <span>
                      <MathText text={line.text} />
                    </span>
                    {line.note && <span className="panel-note">{line.note}</span>}
                  </div>
                ))}
                {q.options.map((o) => {
                  const cls = o.correct ? "ok-text" : o.chosen ? "bad-text" : "muted";
                  const note = o.chosen && o.correct ? "выбран · верный" : o.correct ? "верный" : o.chosen ? "выбран" : "";
                  return (
                    <div key={o.id} className={`panel-opt ${cls}`}>
                      <span className={o.chosen ? "ring filled" : "ring"} />
                      <span>
                        <MathText text={o.text} />
                        {o.imageId && assetUrl && <img className="panel-img small" src={assetUrl(report.workId, o.imageId)} alt="" />}
                      </span>
                      {note && <span className="panel-note">{note}</span>}
                    </div>
                  );
                })}
              </div>
            ))}
          </>
        )}
      </aside>
    </>
  );
}

/** Оценка развёрнутого ответа на месте: балл и комментарий. */
function EssayMark({
  max,
  score,
  comment,
  onSave,
}: {
  max: number;
  score: number | null;
  comment: string;
  onSave: (score: number | null, comment: string) => void;
}) {
  const [value, setValue] = useState(score === null ? "" : String(score).replace(".", ","));
  const [text, setText] = useState(comment);
  const n = value.trim() === "" ? null : Number(value.replace(",", "."));
  const ok = n !== null && Number.isFinite(n) && n >= 0 && n <= max && Math.abs(n * 2 - Math.round(n * 2)) < 1e-9;
  return (
    <div className="essay-mark">
      <label className="meta-field">
        <span className="label">Балл из {formatScore(max)}</span>
        <input className="input short num" inputMode="decimal" value={value} onChange={(e) => setValue(e.target.value)} />
      </label>
      <input className="input" placeholder="Комментарий" value={text} onChange={(e) => setText(e.target.value)} />
      <button className="btn btn-secondary" disabled={!ok} onClick={() => onSave(n, text.trim())}>
        Сохранить
      </button>
      {score !== null && (
        <button className="btn btn-ghost" onClick={() => onSave(null, "")}>
          Снять
        </button>
      )}
    </div>
  );
}
