import { useEffect, useState } from "react";
import { formatScore, type AttemptReport } from "@testor/shared";
import { attemptDetail } from "../api";
import { useAssetUrl } from "../serverUrl";

const STATUS: Record<AttemptReport["status"], string> = {
  in_progress: "ещё отвечает",
  submitted: "сдал сам",
  closed: "закрыта по времени или учителем",
};

/** Разбор работы ученика для учителя: его ответы и правильные варианты. */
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

  useEffect(() => {
    attemptDetail(workId, participantId)
      .then(setReport)
      .catch((e) => setError(String(e)));
  }, [workId, participantId]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  return (
    <div className="modal-backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="modal detail" role="dialog" aria-label="Работа ученика">
        {error && <div className="alert">{error}</div>}
        {!report ? (
          !error && <p className="muted">Загрузка…</p>
        ) : (
          <>
            <div className="detail-head">
              <div>
                <h3>{report.name}</h3>
                <div className="muted small">
                  {report.title} · {STATUS[report.status]}
                </div>
              </div>
              <div className="detail-score">
                {report.status !== "in_progress" && <span className={`grade-badge g${report.grade}`}>{report.grade}</span>}
                <span>
                  {formatScore(report.score)}/{formatScore(report.maxScore)} б. · {Math.round(report.percent)}%
                </span>
              </div>
            </div>
            <ol className="detail-questions">
              {report.questions.map((q) => (
                <li key={q.id} className={q.isCorrect ? "right" : q.answered ? "wrong" : "empty"}>
                  <div className="dq-head">
                    <b>
                      {q.isCorrect ? "✓" : "✗"} Вопрос {q.number}
                    </b>
                    <span className="muted small">
                      {formatScore(q.earned)}/{formatScore(q.points)} б.{!q.answered && " · без ответа"}
                    </span>
                  </div>
                  {q.text && <div className="dq-text">{q.text}</div>}
                  {q.imageId && assetUrl && <img className="dq-img" src={assetUrl(report.workId, q.imageId)} alt="" />}
                  <ul className="dq-options">
                    {q.options.map((o) => (
                      <li key={o.id} className={[o.chosen && "chosen", o.correct && "correct"].filter(Boolean).join(" ")}>
                        <span className="dq-mark">{o.chosen ? "●" : "○"}</span>
                        <span>
                          {o.text}
                          {o.imageId && assetUrl && <img className="dq-img small" src={assetUrl(report.workId, o.imageId)} alt="" />}
                        </span>
                        {o.correct && <span className="dq-tag">верный</span>}
                      </li>
                    ))}
                  </ul>
                </li>
              ))}
            </ol>
          </>
        )}
        <div className="modal-actions">
          <button onClick={onClose}>Закрыть</button>
        </div>
      </div>
    </div>
  );
}
