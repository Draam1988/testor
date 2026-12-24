import { useEffect, useState } from "preact/hooks";
import { formatScore, reviewLines, verdict, VERDICT_SIGN, VERDICT_TEXT, type AttemptReport, type QuestionReport, type StudentWork } from "@testor/shared";
import { assetUrl, workResult } from "./api";
import { Icon } from "./Icon";
import { MathText } from "./MathText";
import { formatNextGrade } from "./resultNote";
import { LateNote } from "./LateNote";

/** S10–S12: работа сдана; результат и разбор — если учитель разрешил. */
export function Finished({ work, name, token, revision, waiting: unsent }: { work: StudentWork; name: string; token: string; revision: number; waiting: number }) {
  const [report, setReport] = useState<AttemptReport | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [showDetails, setShowDetails] = useState(false);
  const [saving, setSaving] = useState(false);

  /** Сохранить разбор картинкой — код рисования грузится только по нажатию. */
  const saveReport = async () => {
    if (!report) return;
    setSaving(true);
    setError(null);
    try {
      const { renderReportImage, saveImage } = await import("./reportImage");
      await saveImage(await renderReportImage(report));
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setSaving(false);
    }
  };
  const saveButton = report !== null && report.questions.length > 0 && work.allowDownload && (
    <button class="btn btn-secondary btn-block" style={{ fontSize: 17 }} disabled={saving} onClick={saveReport}>
      <Icon name="download" size={18} /> {saving ? "Готовлю картинку…" : "Сохранить разбор"}
    </button>
  );

  useEffect(() => {
    if (!work.resultsAvailable || work.pendingReview) { setReport(null); return; }
    // Сначала уходят задержавшиеся ответы: после открытого разбора ученик мог бы их поправить.
    if (unsent) return;
    let alive = true;
    let retry: ReturnType<typeof setTimeout>;
    const load = () => workResult(token).then((result) => {
      if (alive && result.workId === work.id) { setReport(result); setError(null); if (!result.questions.length) setShowDetails(false); }
    }).catch((e) => {
      if (!alive) return;
      setError(e instanceof Error ? e.message : String(e));
      retry = setTimeout(load, 3000);
    });
    load();
    return () => { alive = false; clearTimeout(retry); };
  }, [work.id, work.resultsAvailable, work.pendingReview, token, revision, unsent > 0]);

  const lateNote = <LateNote late={work.lateAnswers} waiting={unsent} />;
  // Пока учитель проверяет развёрнутые ответы, оценки нет: она появится сама.
  const waiting = work.pendingReview || !!report?.pendingReview;
  if (!report || waiting) {
    const closed = work.myStatus === "closed";
    return (
      <div class="state">
        <div class="circle-check small">
          <Icon name="check" size={28} stroke={1.3} />
        </div>
        <div class="title-block">
          <div class="kicker">
            «{work.title}» · {name}
          </div>
          <h1 style={{ fontSize: 44 }}>{closed ? "Время вышло" : "Работа сдана"}</h1>
        </div>
        <div class="rule" />
        <p class="lead">
          {closed ? "Работа сдана автоматически: засчитаны ответы, которые успели дойти." : "Ответы приняты."}
          {waiting && " Развёрнутые ответы проверяет учитель — результат появится здесь."}
          {!waiting && work.results === "manual" && !work.resultsAvailable && " Результат появится здесь, когда учитель его откроет."}
          {!waiting && work.results === "immediate" && !work.resultsAvailable && " Результат появится здесь сам, когда работа закончится: учитель завершит её или выйдет время."}
        </p>
        {lateNote}
        {error && <p class="error-text">{error}</p>}
        <p class="note small">Не закрывайте страницу: учитель может запустить следующую работу.</p>
      </div>
    );
  }

  const right = report.right;
  const hasReview = report.questions.length > 0;
  return (
    <>
      <div class={showDetails ? "result-head compact" : "result-head"}>
        <div class="kicker">{report.title} · оценка</div>
        <div class={`grade g${report.grade}`}>{report.grade}</div>
        <div class="stats">
          <div class="stat">
            <b>
              {formatScore(report.score)} / {formatScore(report.maxScore)}
            </b>
            <span>баллов</span>
          </div>
          <div class="stat">
            <b>{Math.round(report.percent)}%</b>
            <span>результат</span>
          </div>
          <div class="stat">
            <b>
              {right} из {report.total}
            </b>
            <span>верно</span>
          </div>
        </div>
      </div>
      {lateNote}
      {report.reviewLater && <p class="note small center-text">Разбор с верными ответами появится здесь сам, когда учитель завершит работу или выйдет время. Не закрывайте страницу.</p>}
      {report.nextGrade && <p class="note small center-text">{formatNextGrade(report.nextGrade)}</p>}

      {hasReview && !showDetails ? (
        <div class="result-body">
          <button class="btn btn-primary btn-block" style={{ fontSize: 17 }} onClick={() => setShowDetails(true)}>
            Разбор по вопросам <Icon name="chev" size={18} />
          </button>
          {saveButton}
          {error && <p class="error-text center-text">{error}</p>}
          <p class="note small">Не закрывайте страницу: учитель может запустить следующую работу.</p>
        </div>
      ) : hasReview ? (
        <div class="review">
          {report.questions.map((q) => (
            <div key={q.id} class="review-item">
              <div class="review-head">
                <Mark q={q} />
                <span class="kicker">Вопрос {q.number}</span>
                <span class="score">
                  {formatScore(q.earned)} / {formatScore(q.points)}
                </span>
              </div>
              {q.text && <div class="review-q"><MathText text={q.text} /></div>}
              {q.imageId && <img class="q-img" src={assetUrl(report.workId, q.imageId)} alt="" loading="lazy" />}
              {!q.answered && <div class="note small">Нет ответа</div>}
              {reviewLines(q).map((line, i) => (
                <div
                  key={i}
                  class={`review-opt ${line.state === "plain" ? "" : line.state}${line.state === "wrong" || line.note?.startsWith("ваш") ? " chosen" : ""}`}
                >
                  <span class="ring" />
                  <span>
                    <MathText text={line.text} />
                  </span>
                  {line.note && <span class="opt-note">{line.note}</span>}
                </div>
              ))}
              {q.options.map((o) => {
                // В разборе правильные варианты всегда подписаны.
                const cls =
                  o.correct === true ? "right" : !o.chosen ? "" : o.correct === false ? "wrong" : q.isCorrect ? "right" : "wrong";
                const note =
                  o.chosen && o.correct === true ? "ваш ответ · верно" : o.correct === true ? "верный" : o.chosen ? "ваш ответ" : "";
                return (
                  <div key={o.id} class={`review-opt ${cls}${o.chosen ? " chosen" : ""}`}>
                    <span class="ring" />
                    <span>
                      <MathText text={o.text} />
                      {o.imageId && <img class="q-img" src={assetUrl(report.workId, o.imageId)} alt="" loading="lazy" />}
                    </span>
                    {note && <span class="opt-note">{note}</span>}
                  </div>
                );
              })}
            </div>
          ))}
          <div class="buttons" style={{ marginTop: 20 }}>
            {saveButton}
            {error && <p class="error-text center-text">{error}</p>}
          </div>
          <button class="link muted" style={{ marginTop: 12, alignSelf: "center" }} onClick={() => setShowDetails(false)}>
            Свернуть разбор
          </button>
        </div>
      ) : null}
    </>
  );
}

/** Отметка вопроса: часть баллов за развёрнутый ответ — не ошибка. */
function Mark({ q }: { q: QuestionReport }) {
  const v = verdict(q);
  if (v === "right" || v === "wrong")
    return (
      <span class={v === "right" ? "review-mark ok" : "review-mark bad"}>
        <Icon name={v === "right" ? "check" : "x"} size={16} stroke={1.8} />
      </span>
    );
  return (
    <span class="review-mark part">
      {VERDICT_SIGN[v]} <span class="small">{VERDICT_TEXT[v]}</span>
    </span>
  );
}
