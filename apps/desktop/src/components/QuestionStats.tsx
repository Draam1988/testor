import { useEffect, useRef, useState } from "react";
import { formatScore, type QuestionStat } from "@testor/shared";
import { workStats } from "../api";
import { LoadError } from "./LoadError";
import { MathText } from "./MathText";

/**
 * Сводка по вопросам: доля верных; по клику — какие варианты выбирали.
 * stacked — узкая колонка журнала: полоска под строкой.
 */
export function QuestionStats({ workId, version, stacked }: { workId: string; version: string; stacked?: boolean }) {
  const [stats, setStats] = useState<QuestionStat[] | null>(null);
  const [open, setOpen] = useState<string | null>(null);

  const [error, setError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);

  // Ответ показывается, если он новее показанного. Ждать только последнего нельзя: при частых
  // событиях и медленном диске сводка не обновилась бы ни разу.
  const asked = useRef(0);
  const shown = useRef(0);
  useEffect(() => {
    // Ответы о прежней работе — уже не сюда.
    shown.current = asked.current;
  }, [workId]);
  useEffect(() => {
    const mine = ++asked.current;
    const fresh = () => mine > shown.current && !!(shown.current = mine);
    workStats(workId)
      .then((list) => {
        if (!fresh()) return;
        setStats(list);
        setError(null);
      })
      .catch((e) => fresh() && setError(String(e)));
  }, [workId, version, attempt]);

  const problem = <LoadError error={error} onRetry={() => setAttempt((n) => n + 1)} stale={stats !== null} />;
  if (!stats) return problem;
  return (
    <div className={stacked ? "qstats stacked" : "qstats"}>
      {problem}
      {stats.map((q) => {
        // Развёрнутый ответ: доля набранных баллов у проверенных; до проверки он ни верный, ни неверный.
        const essay = q.type === "essay";
        const pct = essay
          ? q.avgScore !== null && q.points > 0 ? Math.round((100 * q.avgScore) / q.points) : null
          : q.answered ? Math.round((100 * q.correct) / q.answered) : null;
        const tone = pct === null ? "" : pct >= 70 ? "good" : pct >= 40 ? "mid" : "bad";
        const bar = (
          <span className={`bar ${tone}`}>
            <span style={{ width: `${pct ?? 0}%` }} />
          </span>
        );
        return (
          <div key={q.id} className="qstat">
            <button className="qstat-row" onClick={() => setOpen(open === q.id ? null : q.id)} aria-expanded={open === q.id}>
              <span className="qstat-num">{q.number}</span>
              <span className="qstat-text">{q.text ? <MathText text={q.text} /> : "Вопрос с картинкой"}</span>
              {!stacked && bar}
              <span className="qstat-val num">{q.answered === 0 ? "нет ответов" : !essay ? `${q.correct} из ${q.answered}` : q.avgScore === null ? (q.waiting ? "ждёт проверки" : "ещё пишут") : `ср. балл ${formatScore(q.avgScore)} из ${formatScore(q.points)}`}</span>
            </button>
            {stacked && bar}
            {open === q.id && (
              <div className="qstat-options">
                {q.options.map((o) => (
                  <div key={o.id} className={o.correct ? "ok-text" : ""}>
                    <span>
                      {o.text ? <MathText text={o.text} /> : "картинка"} {o.correct && <i className="small">верный</i>}
                    </span>
                    <span className="num">выбрали {o.chosen}</span>
                  </div>
                ))}
                {q.wrongAnswers.length > 0 && <div className="kicker" style={{ marginTop: 6 }}>Частые ошибки</div>}
                {q.wrongAnswers.map((w) => (
                  <div key={w.text} className="bad-text">
                    <span>{w.text}</span>
                    <span className="num">{w.count}</span>
                  </div>
                ))}
                {essay && q.reviewed + q.waiting > 0 && (
                  <>
                    <div>
                      <span>проверено</span>
                      <span className="num">{q.reviewed} из {q.reviewed + q.waiting}</span>
                    </div>
                    <div>
                      <span>полный балл</span>
                      <span className="num">{q.correct}</span>
                    </div>
                    {q.waiting > 0 && (
                      <div className="warn-text">
                        <span>ждут проверки</span>
                        <span className="num">{q.waiting}</span>
                      </div>
                    )}
                  </>
                )}
                {q.attempts > q.answered && (
                  <div className="muted">
                    <span>без ответа</span>
                    <span className="num">{q.attempts - q.answered}</span>
                  </div>
                )}
              </div>
            )}
          </div>
        );
      })}
    </div>
  );
}
