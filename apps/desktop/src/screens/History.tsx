import { useEffect, useState } from "react";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import { formatScore, type LessonSummary, type WorkResults } from "@testor/shared";
import { historyExportCsv, historyOverview, historyWork, testsDir } from "../api";
import { AttemptDetail } from "../components/AttemptDetail";
import { QuestionStats } from "../components/QuestionStats";

const dateTime = (ms: number) =>
  new Date(ms).toLocaleString([], { day: "numeric", month: "long", hour: "2-digit", minute: "2-digit" });

/** Журнал: проведённые уроки и работы, результаты, выгрузка в Excel. */
export function History() {
  const [lessons, setLessons] = useState<LessonSummary[] | null>(null);
  const [workId, setWorkId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    historyOverview()
      .then(setLessons)
      .catch((e) => setError(String(e)));
  }, [workId]);

  if (workId) return <WorkResultsView workId={workId} onBack={() => setWorkId(null)} />;

  return (
    <div className="app history">
      {error && <div className="alert">{error}</div>}
      {lessons && lessons.length === 0 && (
        <div className="empty-state">
          <h2>Журнал пуст</h2>
          <p className="muted">Здесь появятся проведённые работы: кто писал, баллы, оценки и разбор по вопросам.</p>
        </div>
      )}
      {lessons?.map(({ lesson, works }) => (
        <section key={lesson.id} className="history-lesson">
          <div className="history-lesson-head">
            <b>{dateTime(lesson.startedAt)}</b>
            <span className="muted">
              {lesson.className ?? "открытый урок"}
              {!lesson.endedAt && " · идёт сейчас"}
            </span>
          </div>
          <ul className="history-works">
            {works.map((w) => (
              <li key={w.work.id}>
                <button onClick={() => setWorkId(w.work.id)}>
                  <span className="hw-title">{w.work.title}</span>
                  <span className="muted small">
                    {new Date(w.work.startedAt).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}
                    {w.work.endedAt === null && " · идёт"}
                  </span>
                  <span className="hw-stat">
                    писали: {w.participants}
                    {w.finished < w.participants && `, сдали: ${w.finished}`}
                  </span>
                  <span className="hw-avg">
                    {w.avgPercent === null ? "—" : `в среднем ${Math.round(w.avgPercent)}%`}
                  </span>
                </button>
              </li>
            ))}
          </ul>
        </section>
      ))}
    </div>
  );
}

/** Русское склонение после числа: 1 ученик, 2 ученика, 5 учеников. */
function plural(n: number, [one, few, many]: [string, string, string]) {
  const m10 = n % 10;
  const m100 = n % 100;
  if (m10 === 1 && m100 !== 11) return one;
  if (m10 >= 2 && m10 <= 4 && (m100 < 12 || m100 > 14)) return few;
  return many;
}

const STATUS: Record<string, string> = { in_progress: "не сдал", submitted: "сдал", closed: "время вышло" };

function WorkResultsView({ workId, onBack }: { workId: string; onBack: () => void }) {
  const [r, setR] = useState<WorkResults | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [detailOf, setDetailOf] = useState<string | null>(null);

  useEffect(() => {
    historyWork(workId)
      .then(setR)
      .catch((e) => setError(String(e)));
  }, [workId]);

  const exportCsv = async () => {
    if (!r) return;
    const date = new Date(r.work.startedAt).toISOString().slice(0, 10);
    const name = `${r.work.title} ${r.lesson.className ?? ""} ${date}`.replace(/[\\/:*?"<>|]/g, "_").replace(/\s+/g, " ").trim();
    const path = await saveDialog({
      title: "Сохранить результаты",
      defaultPath: `${await testsDir()}/${name}.csv`,
      filters: [{ name: "Таблица (CSV для Excel)", extensions: ["csv"] }],
    });
    if (!path) return;
    try {
      await historyExportCsv(workId, path.toLowerCase().endsWith(".csv") ? path : `${path}.csv`);
      setNotice(`Сохранено: ${path}`);
    } catch (e) {
      setError(String(e));
    }
  };

  const graded = r?.rows.filter((x) => x.grade !== null) ?? [];
  const avg = graded.length ? graded.reduce((s, x) => s + (x.percent ?? 0), 0) / graded.length : null;
  const dist = [5, 4, 3, 2].map((g) => [g, graded.filter((x) => x.grade === g).length] as const);

  return (
    <div className="app history">
      <button className="ghost" onClick={onBack}>
        ← Журнал
      </button>
      {error && <div className="alert">{error}</div>}
      {notice && <div className="notice">{notice}</div>}
      {r && (
        <>
          <div className="results-head">
            <div>
              <h2>{r.work.title}</h2>
              <span className="muted">
                {dateTime(r.work.startedAt)} · {r.lesson.className ?? "открытый урок"} · вопросов: {r.work.questionCount}, баллов:{" "}
                {formatScore(r.work.maxScore)}
              </span>
            </div>
            <span className="spacer" />
            <button className="primary" onClick={exportCsv} disabled={!r.rows.length}>
              Выгрузить в Excel (CSV)
            </button>
          </div>

          {graded.length > 0 && (
            <div className="summary-tiles">
              <div className="tile">
                <b>{Math.round(avg!)}%</b>
                <span className="muted small">средний результат</span>
              </div>
              {dist.map(([g, n]) => (
                <div key={g} className="tile">
                  <b>
                    <span className={`grade-badge g${g}`}>{g}</span> {n}
                  </b>
                  <span className="muted small">{plural(n, ["ученик", "ученика", "учеников"])}</span>
                </div>
              ))}
            </div>
          )}

          <section className="results-table-wrap">
            <table className="results-table">
              <thead>
                <tr>
                  <th>№</th>
                  <th className="name-col">Ученик</th>
                  <th>Статус</th>
                  <th>Баллы</th>
                  <th>%</th>
                  <th>Оценка</th>
                  {r.questionPoints.map((_, i) => (
                    <th key={i} className="q-col" title={`Вопрос ${i + 1}`}>
                      {i + 1}
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {r.rows.map((row, i) => (
                  <tr key={row.participantId} onClick={() => setDetailOf(row.participantId)} title="Открыть работу ученика">
                    <td className="muted">{i + 1}</td>
                    <td className="name-col">{row.name}</td>
                    <td className={`status-${row.status}`}>{STATUS[row.status]}</td>
                    <td>{row.score === null ? "—" : `${formatScore(row.score)}/${formatScore(r.work.maxScore)}`}</td>
                    <td>{row.percent === null ? "—" : Math.round(row.percent)}</td>
                    <td>{row.grade !== null && <span className={`grade-badge g${row.grade}`}>{row.grade}</span>}</td>
                    {row.perQuestion.map((v, q) => (
                      <td key={q} className={`q-col ${v >= r.questionPoints[q] ? "q-ok" : "q-bad"}`}>
                        {v >= r.questionPoints[q] ? "✓" : "✗"}
                      </td>
                    ))}
                  </tr>
                ))}
              </tbody>
            </table>
            {r.rows.length === 0 && <p className="muted">Никто не открывал эту работу.</p>}
            {r.absent.length > 0 && (
              <p className="muted small absent-list">
                Не писали ({r.absent.length}): {r.absent.join(", ")}
              </p>
            )}
          </section>

          {r.rows.length > 0 && (
            <section>
              <h2>По вопросам</h2>
              <QuestionStats workId={r.work.id} version="" />
            </section>
          )}
          {detailOf && <AttemptDetail workId={r.work.id} participantId={detailOf} onClose={() => setDetailOf(null)} />}
        </>
      )}
    </div>
  );
}
