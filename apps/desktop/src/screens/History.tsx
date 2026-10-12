import { useEffect, useState } from "react";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import { formatScore, type LessonSummary, type WorkResults } from "@testor/shared";
import { historyExportCsv, historyOverview, historyWork, testsDir } from "../api";
import { AttemptDetail } from "../components/AttemptDetail";
import { QuestionStats } from "../components/QuestionStats";
import { Icon } from "../components/Icon";
import { count, plural, POINTS, QUESTIONS } from "../text";

/** «12 октября, 14:05». */
const dateTime = (ms: number) => {
  const d = new Date(ms);
  return `${d.toLocaleDateString("ru-RU", { day: "numeric", month: "long" })}, ${d.toLocaleTimeString("ru-RU", { hour: "2-digit", minute: "2-digit" })}`;
};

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
    <div className="page">
      <div className="title-block" style={{ display: "flex", flexDirection: "column", gap: 4 }}>
        <div className="kicker">История работ</div>
        <h1 className="page-title">Журнал</h1>
      </div>
      {error && <div className="alert">{error}</div>}
      {lessons && lessons.length === 0 && (
        <p className="empty-note">Здесь появятся проведённые работы: кто писал, баллы, оценки и разбор по вопросам.</p>
      )}
      {lessons?.map(({ lesson, works }) => (
        <div key={lesson.id} className="jr-lesson">
          <div className="jr-head">
            <span className="jr-date">{dateTime(lesson.startedAt)}</span>
            <span className="muted">{lesson.className ?? "открытый урок"}</span>
            <span className={lesson.endedAt ? "italic small muted" : "italic small ok-text"}>
              {lesson.endedAt ? "завершён" : "идёт сейчас"}
            </span>
          </div>
          {works.map((w) => (
            <button key={w.work.id} className="jr-row" onClick={() => setWorkId(w.work.id)}>
              <span className="lib-title">{w.work.title}</span>
              <span className="num muted">
                {new Date(w.work.startedAt).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}
                {w.work.endedAt === null && " · идёт"}
              </span>
              <span className="muted">
                писали {w.participants} · сдали {w.finished}
              </span>
              <span className="jr-avg">
                {w.avgPercent === null ? (
                  <span className="muted">—</span>
                ) : (
                  <>
                    <b className="num">{Math.round(w.avgPercent)}%</b> <span className="small muted">в среднем</span>
                  </>
                )}
              </span>
              <span className="muted">
                <Icon name="chev" />
              </span>
            </button>
          ))}
        </div>
      ))}
    </div>
  );
}

const STATUS: Record<string, string> = { in_progress: "не сдано", submitted: "сдано", closed: "время вышло" };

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
    <div className="page">
      {error && <div className="alert">{error}</div>}
      {r && (
        <>
          <div className="page-head">
            <div className="title-block">
              <button className="link back-link" onClick={onBack}>
                <Icon name="back" size={14} /> Журнал
              </button>
              <div className="kicker">
                {dateTime(r.work.startedAt)} · {r.lesson.className ?? "открытый урок"} · {count(r.work.questionCount, QUESTIONS)},{" "}
                {count(r.work.maxScore, POINTS)}
              </div>
              <h1 className="page-title">{r.work.title}</h1>
            </div>
            <button className="btn btn-primary btn-tall" onClick={exportCsv} disabled={!r.rows.length}>
              <Icon name="download" /> Выгрузить в Excel (CSV)
            </button>
          </div>
          {notice && (
            <div className="notice">
              <Icon name="check" size={12} stroke={2.2} /> {notice}
            </div>
          )}

          {graded.length > 0 && (
            <div className="summary-strip">
              <div className="summary-main">
                <span className="big-num num" style={{ fontSize: 46 }}>
                  {Math.round(avg!)}%
                </span>
                <span className="small muted">средний результат</span>
              </div>
              {dist.map(([g, n]) => (
                <div key={g} className="summary-cell">
                  <span className={`grade lg g${g}`}>{g}</span>
                  <span className="summary-n">
                    <b className="num">{n}</b>
                    <span className="small muted">{plural(n, ["ученик", "ученика", "учеников"])}</span>
                  </span>
                </div>
              ))}
            </div>
          )}

          <div className="results-cols">
            <div className="results-table">
              <div className="res-row res-head" style={gridStyle(r.questionPoints.length)}>
                <span>№</span>
                <span>Ученик</span>
                <span>Статус</span>
                <span>Баллы</span>
                <span>%</span>
                <span>Оценка</span>
                <span className="res-qs">{r.questionPoints.map((_, i) => i + 1).join(" · ")}</span>
              </div>
              {r.rows.map((row, i) => (
                <button
                  key={row.participantId}
                  className="res-row"
                  style={gridStyle(r.questionPoints.length)}
                  onClick={() => setDetailOf(row.participantId)}
                  title="Открыть работу ученика"
                >
                  <span className="muted num">{i + 1}</span>
                  <span className="res-name">{row.name}</span>
                  <span className={`italic small ${row.status === "closed" ? "warn-text" : row.status === "in_progress" ? "muted" : ""}`}>
                    {STATUS[row.status]}
                  </span>
                  <span className="num">{row.score === null ? "—" : `${formatScore(row.score)} / ${formatScore(r.work.maxScore)}`}</span>
                  <span className="num">{row.percent === null ? "—" : Math.round(row.percent)}</span>
                  <span>{row.grade !== null && <span className={`grade g${row.grade}`}>{row.grade}</span>}</span>
                  <span className="res-qs marks">
                    {row.status !== "in_progress" &&
                      row.perQuestion.map((v, q) =>
                        v >= r.questionPoints[q] ? (
                          <span key={q} className="ok-text">
                            <Icon name="check" stroke={1.8} />
                          </span>
                        ) : (
                          <span key={q} className="bad-text">
                            <Icon name="x" stroke={1.8} />
                          </span>
                        ),
                      )}
                  </span>
                </button>
              ))}
              {r.rows.length === 0 && <p className="empty-note">Никто не открывал эту работу.</p>}
              {r.absent.length > 0 && (
                <div className="italic small muted" style={{ paddingTop: 12 }}>
                  Не писали ({r.absent.length}): {r.absent.join(", ")}
                </div>
              )}
            </div>
            {r.rows.length > 0 && (
              <div>
                <div className="section-head" style={{ fontSize: 24 }}>
                  По вопросам
                </div>
                <QuestionStats workId={r.work.id} version="" stacked />
              </div>
            )}
          </div>
          {detailOf && <AttemptDetail workId={r.work.id} participantId={detailOf} onClose={() => setDetailOf(null)} />}
        </>
      )}
    </div>
  );
}

/** Колонка отметок по вопросам растёт с их числом. */
const gridStyle = (questions: number) => ({
  gridTemplateColumns: `36px minmax(140px, 1fr) 120px 80px 50px 70px ${Math.max(90, questions * 23)}px`,
});
