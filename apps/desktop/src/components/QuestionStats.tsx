import { useEffect, useState } from "react";
import { formatScore, type QuestionStat } from "@testor/shared";
import { workStats } from "../api";
import { MathText } from "./MathText";

/**
 * Сводка по вопросам: доля верных; по клику — какие варианты выбирали.
 * stacked — узкая колонка журнала: полоска под строкой.
 */
export function QuestionStats({ workId, version, stacked }: { workId: string; version: string; stacked?: boolean }) {
  const [stats, setStats] = useState<QuestionStat[] | null>(null);
  const [open, setOpen] = useState<string | null>(null);

  useEffect(() => {
    workStats(workId).then(setStats).catch(() => setStats([]));
  }, [workId, version]);

  if (!stats) return null;
  return (
    <div className={stacked ? "qstats stacked" : "qstats"}>
      {stats.map((q) => {
        // Развёрнутый ответ: доля набранных баллов у проверенных; до проверки он ни верный, ни неверный.
        const essay = q.type === "essay";
        const pct = essay
          ? q.avgScore !== null && q.points > 0 ? Math.round((100 * q.avgScore) / q.points) : null
          : q.answered ? Math.round((100 * q.correct) / q.answered) : null;
        const waiting = essay ? q.answered - q.reviewed : 0;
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
              <span className="qstat-val num">{q.answered === 0 ? "нет ответов" : !essay ? `${q.correct} из ${q.answered}` : q.avgScore === null ? "ждёт проверки" : `в среднем ${formatScore(q.avgScore)} из ${formatScore(q.points)}`}</span>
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
                {essay && q.answered > 0 && (
                  <>
                    <div>
                      <span>проверено</span>
                      <span className="num">{q.reviewed} из {q.answered}</span>
                    </div>
                    <div>
                      <span>полный балл</span>
                      <span className="num">{q.correct}</span>
                    </div>
                    {waiting > 0 && (
                      <div className="warn-text">
                        <span>ждут проверки</span>
                        <span className="num">{waiting}</span>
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
