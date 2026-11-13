import { useEffect, useMemo, useState } from "react";
import type { ClassJournal, JournalColumn } from "@testor/shared";
import { historyClass } from "../api";
import { AttemptDetail } from "./AttemptDetail";

/** «12 октября» — группировка колонок по дню. */
const dayOf = (ms: number) => new Date(ms).toLocaleDateString("ru-RU", { day: "numeric", month: "long" });
const timeOf = (ms: number) => new Date(ms).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });

interface Detail {
  workId: string;
  participantId: string;
}

/**
 * Журнал класса «ученики × работы», как в бумажном журнале: строки — ученики,
 * колонки — работы по порядку проведения (несколько в один день — несколько
 * колонок под одной датой). Клик по клетке — разбор попытки, по колонке — работа.
 */
export function ClassMatrix({
  classId,
  classLabel,
  onOpenWork,
}: {
  classId: string | null;
  classLabel: string;
  onOpenWork: (workId: string) => void;
}) {
  const [data, setData] = useState<ClassJournal | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [detail, setDetail] = useState<Detail | null>(null);

  useEffect(() => {
    let alive = true;
    setData(null);
    historyClass(classId)
      .then((d) => {
        if (alive) {
          setData(d);
          setError(null);
        }
      })
      .catch((e) => alive && setError(String(e)));
    return () => {
      alive = false;
    };
  }, [classId]);

  // Колонки сгруппированы по дню: у дня одна шапка на все его работы.
  const groups = useMemo(() => {
    const out: { day: string; columns: JournalColumn[] }[] = [];
    for (const column of data?.columns ?? []) {
      const day = dayOf(column.startedAt);
      const last = out[out.length - 1];
      if (last && last.day === day) last.columns.push(column);
      else out.push({ day, columns: [column] });
    }
    return out;
  }, [data]);

  const cellFor = (rowId: string, workId: string) => data?.cells.find((c) => c.rowId === rowId && c.workId === workId);
  const avgOf = (workId: string) => {
    const percents = (data?.cells ?? []).filter((c) => c.workId === workId && c.percent !== null).map((c) => c.percent!);
    return percents.length ? Math.round(percents.reduce((a, b) => a + b, 0) / percents.length) : null;
  };

  if (error) return <div className="alert">{error}</div>;
  if (!data) return <p className="empty-note">Загружаю…</p>;
  if (data.columns.length === 0)
    return (
      <p className="empty-note">
        {classId
          ? `В классе «${classLabel}» пока не проводились работы. Начните урок и запустите работу — она появится здесь.`
          : "Открытых уроков (без класса) пока не было."}
      </p>
    );

  return (
    <div className="jmatrix-wrap">
      <table className="jmatrix">
        <thead>
          <tr>
            <th className="jm-name" rowSpan={2}>
              Ученик
            </th>
            {groups.map((g) => (
              <th key={g.day} colSpan={g.columns.length} className="jm-day">
                {g.day}
              </th>
            ))}
          </tr>
          <tr>
            {data.columns.map((c) => (
              <th key={c.workId} className="jm-work">
                <button className="jm-work-btn" title={`«${c.title}» — открыть результаты работы`} onClick={() => onOpenWork(c.workId)}>
                  <span className="jm-work-time num">{timeOf(c.startedAt)}</span>
                  <span className="jm-work-title">{c.title}</span>
                </button>
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {data.rows.map((row, i) => (
            <tr key={row.id}>
              <td className="jm-name">
                <span className="muted num jm-n">{i + 1}</span> {row.name}
              </td>
              {data.columns.map((c) => {
                const cell = cellFor(row.id, c.workId);
                if (!cell)
                  return (
                    <td key={c.workId} className="jm-cell empty" title="Не писал эту работу">
                      —
                    </td>
                  );
                if (cell.status === "in_progress")
                  return (
                    <td key={c.workId} className="jm-cell empty" title="Работа ещё идёт">
                      …
                    </td>
                  );
                const title = [
                  `«${c.title}»`,
                  cell.percent !== null ? `${Math.round(cell.percent)}%` : null,
                  cell.variant ?? null,
                  cell.pendingReview ? "есть непроверенные ответы" : null,
                ]
                  .filter(Boolean)
                  .join(" · ");
                return (
                  <td key={c.workId} className="jm-cell">
                    <button
                      className={`jm-grade g${cell.grade ?? 0}${cell.pendingReview ? " pending" : ""}`}
                      title={title}
                      onClick={() => setDetail({ workId: c.workId, participantId: cell.participantId })}
                    >
                      {cell.grade ?? "·"}
                    </button>
                  </td>
                );
              })}
            </tr>
          ))}
          <tr className="jm-avg">
            <td className="jm-name muted small">Средний результат</td>
            {data.columns.map((c) => {
              const avg = avgOf(c.workId);
              return (
                <td key={c.workId} className="jm-cell num">
                  {avg === null ? <span className="muted">—</span> : `${avg}%`}
                </td>
              );
            })}
          </tr>
        </tbody>
      </table>
      <p className="muted small jmatrix-hint">Клик по оценке — разбор попытки ученика, клик по колонке — результаты работы.</p>
      {detail && (
        <AttemptDetail
          workId={detail.workId}
          participantId={detail.participantId}
          onClose={() => {
            setDetail(null);
          }}
        />
      )}
    </div>
  );
}
