import { useEffect, useState } from "preact/hooks";
import { formatScore, type AttemptReport, type StudentWork } from "@testor/shared";
import { assetUrl, workResult } from "./api";

/** Работа сдана: результат и разбор, если учитель разрешил; иначе — что ждать. */
export function Finished({ work, name, token }: { work: StudentWork; name: string; token: string }) {
  const [report, setReport] = useState<AttemptReport | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [showDetails, setShowDetails] = useState(false);

  useEffect(() => {
    if (!work.resultsAvailable) return;
    workResult(token)
      .then(setReport)
      .catch((e) => setError(e instanceof Error ? e.message : String(e)));
  }, [work.id, work.resultsAvailable, token]);

  const title = work.myStatus === "closed" ? "Время вышло — работа сдана" : "Работа сдана";

  if (!report) {
    return (
      <div class="card ok">
        <h2>{title}</h2>
        <div class="big">✓</div>
        <p>
          «{work.title}» — {name}
        </p>
        <p class="muted">
          {work.myStatus === "closed" ? "Засчитаны ответы, которые вы успели дать." : "Ответы приняты. Изменить их уже нельзя."}
        </p>
        {work.results === "manual" && !work.resultsAvailable && (
          <p class="muted">Результаты появятся здесь, когда учитель их откроет.</p>
        )}
        {error && <p class="error-text">{error}</p>}
        <p class="muted small">Не закрывайте страницу: учитель может запустить следующую работу.</p>
      </div>
    );
  }

  const wrong = report.questions.filter((q) => !q.isCorrect).length;
  return (
    <div class="result">
      <div class="card">
        <div class="muted small">{report.title}</div>
        <div class={`grade grade-${report.grade}`}>{report.grade}</div>
        <p class="score">
          {formatScore(report.score)} из {formatScore(report.maxScore)} баллов · {Math.round(report.percent)}%
        </p>
        <p class="muted">
          {wrong === 0 ? "Все ответы верные!" : `Верно: ${report.questions.length - wrong} из ${report.questions.length}`}
        </p>
        <button class="secondary" onClick={() => setShowDetails(!showDetails)}>
          {showDetails ? "Скрыть разбор" : "Разбор по вопросам"}
        </button>
      </div>

      {showDetails && (
        <ol class="review">
          {report.questions.map((q) => (
            <li key={q.id} class={q.isCorrect ? "right" : "wrong"}>
              <div class="review-head">
                <span class="review-mark">{q.isCorrect ? "✓" : "✗"}</span>
                <span class="review-num">Вопрос {q.number}</span>
                <span class="muted small">
                  {formatScore(q.earned)}/{formatScore(q.points)}
                </span>
              </div>
              {q.text && <div class="review-text">{q.text}</div>}
              {q.imageId && <img class="q-img" src={assetUrl(report.workId, q.imageId)} alt="" loading="lazy" />}
              {!q.answered && <div class="muted small">Нет ответа</div>}
              <ul class="review-options">
                {q.options.map((o) => (
                  <li
                    key={o.id}
                    class={[o.chosen && "chosen", o.correct === true && "is-correct", o.chosen && o.correct === false && "is-wrong"]
                      .filter(Boolean)
                      .join(" ")}
                  >
                    <span class="review-opt-mark">{o.chosen ? "●" : "○"}</span>
                    <span>
                      {o.text}
                      {o.imageId && <img class="q-img" src={assetUrl(report.workId, o.imageId)} alt="" loading="lazy" />}
                    </span>
                    {o.correct === true && <span class="review-tag">верный</span>}
                  </li>
                ))}
              </ul>
            </li>
          ))}
        </ol>
      )}
      <p class="muted small center">Не закрывайте страницу: учитель может запустить следующую работу.</p>
    </div>
  );
}
