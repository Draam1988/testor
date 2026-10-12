import { useEffect, useState } from "react";
import { formatScore, reviewLines, type AttemptReport } from "@testor/shared";
import { attemptDetail } from "../api";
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
    <>
      <div className="side-backdrop" onClick={onClose} />
      <aside className="side-panel" role="dialog" aria-label="Работа ученика">
        {error && <div className="alert">{error}</div>}
        {report && (
          <>
            <div className="panel-head">
              <div className="title-block">
                <div className="kicker">
                  {report.title} · {STATUS[report.status]}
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
