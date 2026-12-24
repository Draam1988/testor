import { ActivityIndicator } from "../components/ActivityIndicator";
import { useEffect, useRef, useState } from "react";
import { formatScore, VERDICT_SIGN, VERDICT_TEXT, type JournalClass, type LessonSummary, type WorkResults } from "@testor/shared";
import { historyClasses, historyClear, historyDeleteLesson, historyDeleteWork, historyExportXlsx, historyOverview, historyWork, openDataFolder } from "../api";
import { Radio } from "../components/Controls";
import { LoadError } from "../components/LoadError";
import { useDialog } from "../components/Dialog";
import { Backups } from "../components/Backups";
import { AttemptDetail } from "../components/AttemptDetail";
import { ReviewDialog } from "../components/ReviewDialog";
import { QuestionStats } from "../components/QuestionStats";
import { ClassMatrix } from "../components/ClassMatrix";
import { JournalSubjectFilter, subjectKey, subjectLabel } from "../components/JournalSubjectFilter";
import { Icon } from "../components/Icon";
import { chooseResultsPath } from "../journalExport";
import { count, plural, POINTS, QUESTIONS } from "../text";

/** «12 октября, 14:05». */
const dateTime = (ms: number) => {
  const d = new Date(ms);
  return `${d.toLocaleDateString("ru-RU", { day: "numeric", month: "long" })}, ${d.toLocaleTimeString("ru-RU", { hour: "2-digit", minute: "2-digit" })}`;
};

/** Журнал: «ученики × работы» по классам и лента всех работ. */
export function History() {
  const [classes, setClasses] = useState<JournalClass[]>([]);
  const [classId, setClassId] = useState<string | null | undefined>(undefined);
  const [subject, setSubject] = useState("");
  const [mode, setMode] = useState<"class" | "works">("class");
  const [lessons, setLessons] = useState<LessonSummary[] | null>(null);
  const [workId, setWorkId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [clearOpen, setClearOpen] = useState(false);
  const [copiesOpen, setCopiesOpen] = useState(false);
  const [restoring, setRestoring] = useState(false);
  const closeCopies = () => !restoring && setCopiesOpen(false);
  useEffect(() => {
    if (!copiesOpen || restoring) return;
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && setCopiesOpen(false);
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [copiesOpen, restoring]);
  /** Перед удалением копируется весь журнал — на большом это секунды. */
  const [deleting, setDeleting] = useState(false);
  const [dialog, ask] = useDialog();

  // Старый ответ, пришедший позже нового, вернул бы удалённую работу.
  const asked = useRef(0);
  const load = () => {
    const mine = ++asked.current;
    const fresh = () => mine === asked.current;
    // Удалённый класс исчезает из списка вместе со своей последней работой.
    Promise.all([historyOverview(), historyClasses()])
      .then(([lessons, list]) => {
        if (!fresh()) return;
        setLessons(lessons);
        setClasses(list);
        setClassId((cur) => (cur === null || list.some((c) => c.id === cur) ? (cur as string | null) : list[0]?.id ?? null));
        setLoadError(null);
      })
      .catch((e) => fresh() && setLoadError(String(e)));
  };

  useEffect(() => {
    load();
  }, [workId]);

  const deleteLesson = async (l: LessonSummary) => {
    const ok = await ask({
      title: "Удалить урок из журнала?",
      text: `${dateTime(l.lesson.startedAt)}, ${l.lesson.className ?? "открытый урок"}: работ — ${l.works.length}. Результаты удалятся; вернуть их можно только со всем журналом из копии. Классы и тесты не затрагиваются.`,
      buttons: [
        { id: "cancel", label: "Отмена" },
        { id: "delete", label: "Удалить", kind: "danger" },
      ],
    });
    if (ok !== "delete") return;
    setDeleting(true);
    try {
      await historyDeleteLesson(l.lesson.id);
      load();
    } catch (e) {
      setError(String(e));
    } finally {
      setDeleting(false);
    }
  };

  if (workId) return <WorkResultsView workId={workId} onBack={() => setWorkId(null)} />;

  const selectedClass = classes.find((c) => c.id === classId);
  const selectClass = (id: string | null) => {
    if (id === classId) return;
    setClassId(id);
    setSubject("");
  };
  return (
    <div className="page journal">
      <div className="page-head">
        <div className="title-block">
          <div className="kicker">История работ</div>
          <h1 className="page-title">Журнал</h1>
        </div>
        <div className="page-actions">
          <div className="seg" role="radiogroup" aria-label="Вид журнала">
            <button className={mode === "class" ? "on" : ""} onClick={() => setMode("class")} role="radio" aria-checked={mode === "class"}>
              По классам
            </button>
            <button className={mode === "works" ? "on" : ""} onClick={() => setMode("works")} role="radio" aria-checked={mode === "works"}>
              Все работы
            </button>
          </div>
          <button className="btn btn-secondary btn-tall" onClick={() => setCopiesOpen(true)}>
            Копии…
          </button>
          {mode === "works" && lessons && lessons.length > 0 && (
            <button className="btn btn-secondary btn-tall" onClick={() => setClearOpen(true)}>
              <Icon name="trash" /> Очистить журнал…
            </button>
          )}
        </div>
      </div>
      <LoadError error={loadError} onRetry={load} stale={lessons !== null} />
      {error && (
        <div className="alert" onClick={() => setError(null)}>
          {error}
        </div>
      )}

      {mode === "class" ? (
        <>
          <div className="journal-tabs">
            {classes.map((c) => (
              <button key={c.id} className={`journal-tab${c.id === classId ? " on" : ""}`} onClick={() => selectClass(c.id)}>
                {c.name}
                {c.removed && <span className="muted small"> удалён</span>}
              </button>
            ))}
            <button className={`journal-tab${classId === null ? " on" : ""}`} onClick={() => selectClass(null)}>
              Без класса
            </button>
          </div>
          {lessons !== null && classId !== undefined && classes.length === 0 && (
            <p className="empty-note">Классов пока нет — создайте их в разделе «Классы». Открытые уроки без класса попадут на вкладку «Без класса».</p>
          )}
          {classId !== undefined && (
            <ClassMatrix
              key={classId ?? "open"}
              classId={classId}
              classLabel={selectedClass?.name ?? "Без класса"}
              removed={selectedClass?.removed}
              subject={subject}
              onSubjectChange={setSubject}
              onOpenWork={setWorkId}
            />
          )}
        </>
      ) : (
        <WorksFeed lessons={lessons} classes={classes} deleting={deleting} onDeleteLesson={deleteLesson} onOpenWork={setWorkId} />
      )}

      {copiesOpen && (
        <div className="backdrop" onMouseDown={(e) => e.target === e.currentTarget && closeCopies()}>
          <div className="dialog" role="dialog" aria-modal="true" aria-label="Копии журнала">
            <h3>Копии журнала</h3>
            <p className="dialog-text">Программа сама делает копию раз в день и после уроков и хранит семь последних таких дней; ещё одна копия делается перед удалением из журнала. Копии лежат на этом же компьютере: от поломки диска они не спасут.</p>
            {/* После восстановления всё на экранах устарело: окно открывается заново. */}
            <Backups onBusy={setRestoring} onDone={() => location.reload()} />
            <div className="dialog-actions">
              <button className="btn btn-secondary" onClick={() => openDataFolder().catch((e) => setError(String(e)))}>
                Открыть папку
              </button>
              <button className="btn btn-primary" autoFocus disabled={restoring} onClick={closeCopies}>
                Закрыть
              </button>
            </div>
          </div>
        </div>
      )}
      {clearOpen && lessons && (
        <ClearHistory
          lessons={lessons}
          onClose={() => setClearOpen(false)}
          onCleared={() => {
            setClearOpen(false);
            load();
          }}
          onError={setError}
        />
      )}
      {dialog}
    </div>
  );
}

/** Лента всех работ: поиск по названию, фильтры по классу и предмету. */
function WorksFeed({
  lessons,
  classes,
  deleting,
  onDeleteLesson,
  onOpenWork,
}: {
  lessons: LessonSummary[] | null;
  classes: JournalClass[];
  deleting: boolean;
  onDeleteLesson: (l: LessonSummary) => void;
  onOpenWork: (workId: string) => void;
}) {
  const [query, setQuery] = useState("");
  const [classFilter, setClassFilter] = useState("");
  const [subject, setSubject] = useState("");

  // По id, а не по имени: удалённый «5А» и новый «5А» — разные классы.
  const classOf = (l: LessonSummary["lesson"]) => l.classId ?? "нет";
  const isRemoved = (l: LessonSummary["lesson"]) => !!classes.find((c) => c.id === l.classId)?.removed;
  const feedClasses = new Map((lessons ?? []).map(({ lesson: l }) => [classOf(l), l.className ? `${l.className}${isRemoved(l) ? " (удалён)" : ""}` : "Без класса"]));
  const selectedClass = feedClasses.has(classFilter) ? classFilter : "";
  const allWorks = (lessons ?? []).flatMap(({ works }) => works);
  const selectedSubject = allWorks.some((w) => subjectKey(w.subject) === subject) ? subject : "";
  const q = query.trim().toLowerCase();
  const filtered = (lessons ?? []).flatMap((summary) => {
    if (selectedClass && classOf(summary.lesson) !== selectedClass) return [];
    const visibleWorks = summary.works.filter((w) => !selectedSubject || subjectKey(w.subject) === selectedSubject);
    if (!visibleWorks.length || (q && !visibleWorks.some((w) => w.work.title.toLowerCase().includes(q)))) return [];
    return [{ summary, visibleWorks }];
  });

  return (
    <>
      <div className="journal-filters">
        <input
          className="input journal-search"
          placeholder="Поиск по названию работы…"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
        <select className="select" value={selectedClass} onChange={(e) => setClassFilter(e.target.value)}>
          <option value="">Все классы</option>
          {[...feedClasses].map(([id, name]) => (
            <option key={id} value={id}>
              {name}
            </option>
          ))}
        </select>
        <JournalSubjectFilter works={allWorks} value={selectedSubject} onChange={setSubject} />
      </div>
      {lessons && lessons.length === 0 && (
        <p className="empty-note">Здесь появятся проведённые работы: кто писал, баллы, оценки и разбор по вопросам.</p>
      )}
      {lessons && lessons.length > 0 && filtered.length === 0 && <p className="empty-note">Под фильтр ничего не попало.</p>}
      {filtered.map(({ summary, visibleWorks }) => {
        const { lesson } = summary;
        return (
          <div key={lesson.id} className="jr-lesson">
            <div className="jr-head">
              <span className="jr-date">{dateTime(lesson.startedAt)}</span>
              <span className="muted">
                {lesson.className ?? "открытый урок"}
                {isRemoved(lesson) && <span className="small"> удалён</span>}
              </span>
              <span className={lesson.endedAt ? "italic small muted" : "italic small ok-text"}>
                {lesson.endedAt ? "завершён" : "идёт сейчас"}
              </span>
              {lesson.endedAt && (
                <button
                  className="btn btn-icon jr-delete"
                  title={deleting ? "Удаляю…" : "Удалить урок из журнала"}
                  disabled={deleting}
                  onClick={() => onDeleteLesson(summary)}
                >
                  <Icon name="trash" />
                </button>
              )}
            </div>
            {visibleWorks.map((w) => (
              <button key={w.work.id} className="jr-row" onClick={() => onOpenWork(w.work.id)}>
                <span className="jr-work-label">
                  <span className="lib-title">{w.work.title}</span>
                  <span className="small muted">{subjectLabel(w.subject)}</span>
                </span>
                <span className="num muted">
                  {new Date(w.work.startedAt).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}
                  {w.work.endedAt === null && " · идёт"}
                </span>
                <span className="muted">
                  писали {w.participants} · сдали {w.finished}
                  {w.pending > 0 && <span className="warn-text" title="Есть непроверенные развёрнутые ответы; в среднее эти работы не входят"> · ждут проверки: {w.pending}</span>}
                  {w.late > 0 && <span className="warn-text" title="Ответы пришли после конца работы — решите, засчитать ли"> · после конца: {w.late}</span>}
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
        );
      })}
    </>
  );
}

const PERIODS: [number | null, string][] = [
  [30, "старше месяца"],
  [182, "старше полугода"],
  [365, "старше года"],
  [null, "всё"],
];

/** Очистка журнала: удалить завершённые уроки старше выбранного срока или все. */
function ClearHistory({
  lessons,
  onClose,
  onCleared,
  onError,
}: {
  lessons: LessonSummary[];
  onClose: () => void;
  onCleared: () => void;
  onError: (e: string) => void;
}) {
  const [days, setDays] = useState<number | null>(30);
  const [busy, setBusy] = useState(false);
  const cutoff = days === null ? Infinity : Date.now() - days * 86_400_000;
  const affected = lessons.filter((l) => l.lesson.endedAt !== null && l.lesson.startedAt < cutoff);
  const works = affected.reduce((s, l) => s + l.works.length, 0);

  const clear = async () => {
    setBusy(true);
    try {
      await historyClear(days);
      onCleared();
    } catch (e) {
      onError(String(e));
      setBusy(false);
    }
  };

  return (
    <div className="backdrop" onMouseDown={(e) => e.target === e.currentTarget && !busy && onClose()}>
      <div className="dialog" role="dialog" aria-label="Очистить журнал">
        <h3>Очистить журнал</h3>
        <div className="dialog-text">Удалить проведённые уроки и их результаты. Классы и тесты не затрагиваются, идущий урок — тоже.</div>
        <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
          {PERIODS.map(([d, label]) => (
            <Radio key={label} checked={days === d} onChange={() => setDays(d)}>
              {label === "всё" ? "Удалить всё" : `Уроки ${label}`}
            </Radio>
          ))}
        </div>
        <div className={affected.length ? "hint warn-text" : "hint"}>
          {affected.length
            ? `Будет удалено: ${count(affected.length, ["урок", "урока", "уроков"])}, ${count(works, ["работа", "работы", "работ"])}. Вернуть их можно только со всем журналом из копии.`
            : "Под выбранный срок уроков нет."}
        </div>
        <div className="dialog-actions">
          <button className="btn btn-secondary" disabled={busy} onClick={onClose}>
            Отмена
          </button>
          <button className="btn btn-secondary danger" disabled={!affected.length || busy} onClick={clear}>
            {busy ? "Удаляю…" : "Удалить"}
          </button>
        </div>
      </div>
    </div>
  );
}

const STATUS: Record<string, string> = { in_progress: "не сдано", submitted: "сдано", closed: "время вышло" };

function WorkResultsView({ workId, onBack }: { workId: string; onBack: () => void }) {
  const [r, setR] = useState<WorkResults | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [detailOf, setDetailOf] = useState<string | null>(null);
  const [reviewing, setReviewing] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const [dialog, ask] = useDialog();
  const reload = () =>
    historyWork(workId)
      .then((next) => {
        setR(next);
        setLoadError(null);
      })
      .catch((e) => setLoadError(String(e)));

  useEffect(() => {
    reload();
  }, [workId]);

  const exportXlsx = async () => {
    if (!r) return;
    const d = new Date(r.work.startedAt);
    const date = d.toLocaleDateString("ru-RU");
    try {
      const target = await chooseResultsPath(`${r.work.title} ${r.lesson.className ?? ""} ${date}`);
      if (!target) return;
      await historyExportXlsx(workId, `${date} ${d.toLocaleTimeString("ru-RU", { hour: "2-digit", minute: "2-digit" })}`, target);
      setNotice(`Сохранено: ${target}`);
    } catch (e) {
      setError(String(e));
    }
  };

  const remove = async () => {
    if (!r) return;
    const ok = await ask({
      title: "Удалить работу из журнала?",
      text: `«${r.work.title}»: результаты ${count(r.rows.length, ["ученика", "учеников", "учеников"])} удалятся; вернуть их можно только со всем журналом из копии. Тест в библиотеке останется.`,
      buttons: [
        { id: "cancel", label: "Отмена" },
        { id: "delete", label: "Удалить", kind: "danger" },
      ],
    });
    if (ok !== "delete") return;
    setDeleting(true);
    try {
      await historyDeleteWork(r.work.id);
      onBack();
    } catch (e) {
      setError(String(e));
      setDeleting(false);
    }
  };

  // Работы с непроверенными ответами в итог не входят: их балл ещё может измениться.
  const graded = r?.rows.filter((x) => x.grade !== null && !x.pendingReview) ?? [];
  const unreviewed = r?.rows.filter((x) => x.pendingReview).length ?? 0;
  const avg = graded.length ? graded.reduce((s, x) => s + (x.percent ?? 0), 0) / graded.length : null;
  const dist = [5, 4, 3, 2].map((g) => [g, graded.filter((x) => x.grade === g).length] as const);

  return (
    <div className="page results">
      {!r && (
        <button className="link back-link" onClick={onBack}>
          <Icon name="back" size={14} /> Журнал
        </button>
      )}
      <LoadError error={loadError} onRetry={reload} stale={r !== null} />
      {error && (
        <div className="alert" onClick={() => setError(null)}>
          {error}
        </div>
      )}
      {r && (
        <>
          <div className="page-head">
            <div className="title-block">
              <button className="link back-link" onClick={onBack}>
                <Icon name="back" size={14} /> Журнал
              </button>
              <div className="kicker">
                {dateTime(r.work.startedAt)} · {r.lesson.className ?? "открытый урок"} · {subjectLabel(r.subject)} · {count(r.work.questionCount, QUESTIONS)},{" "}
                {count(r.work.maxScore, POINTS)}
              </div>
              <h1 className="page-title">{r.work.title}</h1>
            </div>
            <div className="page-actions">
              {r.rows.some((x) => x.pendingReview) && (
                <button className="btn btn-secondary btn-tall" onClick={() => setReviewing(true)}>
                  Проверить развёрнутые ответы · {r.rows.filter((x) => x.pendingReview).length}
                </button>
              )}
              {r.work.endedAt !== null && (
                <button className="btn btn-ghost danger" disabled={deleting} onClick={remove}>
                  <Icon name="trash" /> {deleting ? "Удаляю…" : "Удалить"}
                </button>
              )}
              <button className="btn btn-primary btn-tall" onClick={exportXlsx} disabled={!r.rows.length}>
                <Icon name="download" /> Выгрузить в Excel
              </button>
            </div>
          </div>
          {notice && (
            <div className="notice">
              <Icon name="check" size={12} stroke={2.2} /> {notice}
            </div>
          )}

          {unreviewed > 0 && (
            <p className="small warn-text">
              {graded.length > 0
                ? `Итоги предварительные: без ${count(unreviewed, ["работы", "работ", "работ"])}, где есть непроверенные ответы.`
                : "Средний результат появится, когда вы проверите развёрнутые ответы."}
            </p>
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
                  <span className="res-name">
                    {row.name}
                    {row.variant && <span className="variant-chip">{row.variant.replace("Вариант ", "В")}</span>}
                    <ActivityIndicator watch={row.watch} live={false} />
                  </span>
                  <span className={`italic small ${row.pendingReview || row.status === "closed" ? "warn-text" : row.status === "in_progress" ? "muted" : ""}`}>
                    {row.pendingReview ? "не проверено" : STATUS[row.status]}
                    {row.lateAnswers > 0 && ` · после конца: ${row.lateAnswers}`}
                  </span>
                  <span className="num">{row.score === null ? "—" : `${formatScore(row.score)} / ${formatScore(row.variant ? row.perQuestionMax.reduce((a, b) => a + b, 0) : r.work.maxScore)}`}</span>
                  <span className="num">{row.percent === null ? "—" : Math.round(row.percent)}</span>
                  <span>{row.grade !== null && <span className={`grade g${row.grade}${row.pendingReview || row.lateAnswers > 0 ? " provisional" : ""}`} title={row.pendingReview ? "Предварительно: есть непроверенные ответы" : row.lateAnswers > 0 ? "Предварительно: есть ответы после конца работы" : undefined}>{row.grade}</span>}</span>
                  <span className="res-qs marks">
                    {row.status !== "in_progress" &&
                      row.perQuestion.map((v, q) =>
                        v >= (row.perQuestionMax[q] ?? r.questionPoints[q]) ? (
                          <span key={q} className="ok-text">
                            <Icon name="check" stroke={1.8} />
                          </span>
                        ) : row.perQuestionPending[q] || v > 0 ? (
                          <span key={q} className="warn-text" title={row.perQuestionPending[q] ? VERDICT_TEXT.pending : `${VERDICT_TEXT.partial}: ${formatScore(v)}`}>
                            {row.perQuestionPending[q] ? VERDICT_SIGN.pending : VERDICT_SIGN.partial}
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
              {r.rows.some((x) => x.status !== "in_progress" && x.perQuestion.some((v, q) => x.perQuestionPending[q] || (v > 0 && v < x.perQuestionMax[q]))) && (
                <p className="small muted">
                  {VERDICT_SIGN.partial} — {VERDICT_TEXT.partial}, {VERDICT_SIGN.pending} — {VERDICT_TEXT.pending}
                </p>
              )}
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
                <QuestionStats workId={r.work.id} version={JSON.stringify(r.rows.map((x) => [x.perQuestion, x.perQuestionPending, x.status]))} stacked />
              </div>
            )}
          </div>
          {detailOf && (
            <AttemptDetail
              workId={r.work.id}
              participantId={detailOf}
              onSaved={reload}
              onClose={() => {
                setDetailOf(null);
                reload();
              }}
            />
          )}
          {reviewing && (
            <ReviewDialog
              workId={r.work.id}
              title={r.work.title}
              onSaved={reload}
              onClose={() => {
                setReviewing(false);
                reload();
              }}
            />
          )}
        </>
      )}
      {dialog}
    </div>
  );
}

/** Колонка отметок по вопросам растёт с их числом. */
const gridStyle = (questions: number) => ({
  // Одна на все строки: каждая — своя сетка, и ширина «по содержимому» сдвинула бы колонки длинного имени.
  minWidth: 496 + Math.max(90, questions * 23),
  gridTemplateColumns: `36px minmax(140px, 1fr) 120px 80px 50px 70px ${Math.max(90, questions * 23)}px`,
});
