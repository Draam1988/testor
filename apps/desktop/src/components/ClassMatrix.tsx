import { useEffect, useMemo, useState } from "react";
import type { ClassJournal, JournalColumn } from "@testor/shared";
import { historyClass, historyExportClassXlsx } from "../api";
import { chooseResultsPath } from "../journalExport";
import { AttemptDetail } from "./AttemptDetail";
import { Icon } from "./Icon";
import { LoadError } from "./LoadError";
import { JournalSubjectFilter, subjectKey, subjectLabel } from "./JournalSubjectFilter";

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
  removed = false,
  subject,
  onSubjectChange,
  onOpenWork,
}: {
  classId: string | null;
  classLabel: string;
  /** Класс удалён: в имени файла это видно, чтобы не спутать с новым тёзкой. */
  removed?: boolean;
  subject: string;
  onSubjectChange: (subject: string) => void;
  onOpenWork: (workId: string) => void;
}) {
  const [data, setData] = useState<ClassJournal | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [detail, setDetail] = useState<Detail | null>(null);
  const [exporting, setExporting] = useState(false);
  const [exportError, setExportError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  useEffect(() => setData(null), [classId]);

  // Перечитывается, когда в открытой работе ученика изменили балл, и после её закрытия: ответы могли прийти сами.
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    let alive = true;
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
  }, [classId, attempt]);

  const selectedSubject = data?.columns.some((c) => subjectKey(c.subject) === subject) ? subject : "";
  const { columns, groups } = useMemo(() => {
    const columns = (data?.columns ?? []).filter((c) => !selectedSubject || subjectKey(c.subject) === selectedSubject);
    // У дня одна шапка на все видимые работы.
    const out: { day: string; columns: JournalColumn[] }[] = [];
    for (const column of columns) {
      const day = dayOf(column.startedAt);
      const last = out[out.length - 1];
      if (last && last.day === day) last.columns.push(column);
      else out.push({ day, columns: [column] });
    }
    return { columns, groups: out };
  }, [data, selectedSubject]);

  const exportXlsx = async () => {
    const label = selectedSubject ? subjectLabel(columns[0].subject) : "Все предметы";
    setExporting(true);
    setExportError(null);
    setNotice(null);
    try {
      const path = await chooseResultsPath(`Журнал — ${classLabel}${removed ? " (удалён)" : ""} — ${label}`);
      if (!path) return;
      const works = columns.map(({ workId, startedAt }) => ({
        workId,
        timezoneOffsetMinutes: new Date(startedAt).getTimezoneOffset(),
      }));
      await historyExportClassXlsx(classId, works, path);
      setNotice(`Файл сохранён — ${path}`);
    } catch (e) {
      setExportError(String(e));
    } finally {
      setExporting(false);
    }
  };

  const cellFor = (rowId: string, workId: string) => data?.cells.find((c) => c.rowId === rowId && c.workId === workId);
  const avgOf = (workId: string) => {
    const percents = (data?.cells ?? []).filter((c) => c.workId === workId && c.percent !== null && !c.pendingReview).map((c) => c.percent!);
    return percents.length ? Math.round(percents.reduce((a, b) => a + b, 0) / percents.length) : null;
  };

  // Удалённый, у которого в выбранных работах ничего нет, — строка из одних прочерков.
  const rows = (data?.rows ?? []).filter((row) => !row.removed || columns.some((c) => cellFor(row.id, c.workId)));
  const waitingOf = (workId: string) => (data?.cells ?? []).filter((c) => c.workId === workId && c.pendingReview).length;

  if (error && !data) return <LoadError error={error} onRetry={() => setAttempt((n) => n + 1)} />;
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
    <>
      <LoadError error={error} onRetry={() => setAttempt((n) => n + 1)} stale />
      <div className="journal-filters">
        <JournalSubjectFilter works={data.columns} value={selectedSubject} onChange={onSubjectChange} />
        <button className="btn btn-primary" onClick={exportXlsx} disabled={exporting || !columns.length}>
          <Icon name="download" /> Выгрузить в Excel
        </button>
      </div>
      {exportError && <div className="alert" role="alert">{exportError}</div>}
      {notice && <div className="notice" role="status">{notice}</div>}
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
              {columns.map((c) => (
                <th key={c.workId} className="jm-work">
                  <button className="jm-work-btn" title={`«${c.title}» · ${subjectLabel(c.subject)} — открыть результаты работы`} onClick={() => onOpenWork(c.workId)}>
                    <span className="jm-work-time num">{timeOf(c.startedAt)}</span>
                    <span className="jm-work-title">{c.title}</span>
                    <span className="jm-work-subject">{subjectLabel(c.subject)}</span>
                  </button>
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {rows.map((row, i) => (
              <tr key={row.id}>
                <td className="jm-name">
                  <span className="muted num jm-n">{i + 1}</span> {row.name}
                  {row.removed && <div className="muted small">удалён из класса</div>}
                </td>
                {columns.map((c) => {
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
                    cell.lateAnswers > 0 ? `пришло после конца работы: ${cell.lateAnswers}` : null,
                  ]
                    .filter(Boolean)
                    .join(" · ");
                  return (
                    <td key={c.workId} className="jm-cell">
                      <button
                        className={`jm-grade g${cell.grade ?? 0}${cell.pendingReview || cell.lateAnswers > 0 ? " pending" : ""}`}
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
              <td className="jm-name muted small" title="Без работ, которые ждут проверки">Средний результат</td>
              {columns.map((c) => {
                const avg = avgOf(c.workId);
                return (
                  <td key={c.workId} className="jm-cell num">
                    {avg === null ? <span className="muted">—</span> : `${avg}%`}
                    {waitingOf(c.workId) > 0 && <div className="jm-wait warn-text">ждут: {waitingOf(c.workId)}</div>}
                  </td>
                );
              })}
            </tr>
          </tbody>
        </table>
        <p className="muted small jmatrix-hint">Клик по оценке — разбор попытки ученика, клик по колонке — результаты работы. Оценка курсивом с точкой — предварительная: есть непроверенные ответы или ответы после конца работы. «Ждут» — работы, которые не вошли в средний результат.</p>
        {detail && (
          <AttemptDetail
            workId={detail.workId}
            participantId={detail.participantId}
            onSaved={() => setAttempt((n) => n + 1)}
            onClose={() => {
              setDetail(null);
              setAttempt((n) => n + 1);
            }}
          />
        )}
      </div>
    </>
  );
}
