import { useEffect, useState } from "react";
import type { QuestionStat } from "@testor/shared";
import { workStats } from "../api";

/** Сводка по вопросам: какая доля ответила верно; по клику — какие варианты выбирали. */
export function QuestionStats({ workId, version }: { workId: string; version: string }) {
  const [stats, setStats] = useState<QuestionStat[] | null>(null);
  const [open, setOpen] = useState<string | null>(null);

  useEffect(() => {
    workStats(workId).then(setStats).catch(() => setStats([]));
  }, [workId, version]);

  if (!stats) return null;
  return (
    <div className="qstats">
      {stats.map((q) => {
        const pct = q.answered ? Math.round((100 * q.correct) / q.answered) : null;
        const tone = pct === null ? "none" : pct >= 70 ? "good" : pct >= 40 ? "mid" : "bad";
        return (
          <div key={q.id} className="qstat">
            <button className="qstat-row" onClick={() => setOpen(open === q.id ? null : q.id)}>
              <span className="qstat-num">{q.number}</span>
              <span className="qstat-text">{q.text || "Вопрос с картинкой"}</span>
              <span className={`qstat-bar ${tone}`}>
                <span style={{ width: `${pct ?? 0}%` }} />
              </span>
              <span className="qstat-val">
                {pct === null ? "нет ответов" : `${q.correct} из ${q.answered} верно`}
              </span>
            </button>
            {open === q.id && (
              <ul className="qstat-options">
                {q.options.map((o) => (
                  <li key={o.id} className={o.correct ? "correct" : ""}>
                    <span className="qstat-opt-text">
                      {o.correct && "✓ "}
                      {o.text || "картинка"}
                    </span>
                    <span className="muted">выбрали: {o.chosen}</span>
                  </li>
                ))}
                {q.attempts > q.answered && <li className="muted">без ответа: {q.attempts - q.answered}</li>}
              </ul>
            )}
          </div>
        );
      })}
    </div>
  );
}
