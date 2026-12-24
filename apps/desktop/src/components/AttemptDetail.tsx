import { ActivityFeed } from "./ActivityIndicator";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { formatScore, reviewLines, verdict, VERDICT_SIGN, VERDICT_TEXT, type AttemptReport, type QuestionReport } from "@testor/shared";
import { parseReviewScore, scoreText } from "../reviewScore";
import { useUnsaved } from "../unsaved";
import { useDialog } from "./Dialog";
import { attemptDetail, lateAnswerDecide, reviewAnswer } from "../api";
import { useAssetUrl } from "../serverUrl";
import { count, POINTS } from "../text";
import { Icon } from "./Icon";
import { MathText } from "./MathText";

const STATUS: Record<AttemptReport["status"], string> = {
  in_progress: "ещё отвечает",
  submitted: "сдано",
  closed: "закрыто по времени или учителем",
};

/** T14: работа ученика по вопросам с правильными ответами — панель справа, класс остаётся виден. */
export function AttemptDetail({
  workId,
  participantId,
  offline,
  onSaved,
  onClose: closePanel,
}: {
  workId: string;
  participantId: string;
  /** Телефон не на связи — по пульту. */
  offline?: boolean;
  /** Балл изменился: экран под панелью перечитывает своё. */
  onSaved?: () => void;
  onClose: () => void;
}) {
  const [report, setReport] = useState<AttemptReport | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const assetUrl = useAssetUrl();

  // Ответы могут прийти не по порядку: показывается только последний запрошенный.
  const asked = useRef(0);
  const answered = useRef(0);
  const load = () => {
    const mine = ++asked.current;
    return attemptDetail(workId, participantId)
      .then((r) => { if (mine === asked.current) { setReport(r); setLoadError(null); } })
      .catch((e) => { if (mine === asked.current) setLoadError(String(e)); })
      .finally(() => { if (mine === asked.current) answered.current = mine; });
  };

  // Пока ученик работает, разбор обновляется сам: раз в 2 с, если что-то менялось, и раз в 5 с — ради длительностей.
  const running = report?.status === "in_progress";
  useEffect(() => {
    load();
    let changed = false;
    let ticks = 0;
    const unlisten = listen("lesson-changed", () => { changed = true; });
    const timer = setInterval(() => {
      ticks += 1;
      // Прежний запрос ещё идёт: новый отбросил бы его ответ.
      if (answered.current !== asked.current) return;
      if (!(changed && ticks % 2 === 0) && !(running && ticks % 5 === 0)) return;
      changed = false;
      void load();
    }, 1000);
    return () => {
      asked.current += 1;
      clearInterval(timer);
      void unlisten.then((f) => f());
    };
  }, [workId, participantId, running]);

  // Лента выросла — вопросы и кнопки под рукой учителя остаются на месте.
  const panel = useRef<HTMLElement>(null);
  const activity = useRef<HTMLDivElement>(null);
  const height = useRef<number | null>(null);
  useLayoutEffect(() => {
    const now = activity.current?.offsetHeight ?? null;
    if (panel.current && panel.current.scrollTop > 0 && now !== null && height.current !== null) panel.current.scrollTop += now - height.current;
    height.current = now;
  }, [report]);

  // Введённый, но не сохранённый балл или комментарий при закрытии не пропадает молча.
  const unsaved = useRef(new Set<string>());
  const [dialog, ask] = useDialog();
  const onClose = async () => {
    if (dialog) return;
    if (unsaved.current.size) {
      const choice = await ask({
        title: "Закрыть работу ученика?",
        text: "Балл или комментарий введён, но не сохранён.",
        buttons: [
          { id: "discard", label: "Не сохранять", kind: "danger" },
          { id: "back", label: "Вернуться", kind: "primary" },
        ],
      });
      if (choice !== "discard") return;
    }
    closePanel();
  };

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  return (
    <>
      <div className="side-backdrop" onClick={onClose} />
      <aside ref={panel} className="side-panel" role="dialog" aria-label="Работа ученика">
        {loadError && <div className="alert">{loadError}</div>}
        {error && (
          <div className="alert">
            {error} <button className="link" onClick={() => setError(null)}>Закрыть</button>
          </div>
        )}
        {report && (
          <>
            <div className="panel-head">
              <div className="title-block">
                <div className="kicker">
                  {report.title}{report.variant ? ` · ${report.variant}` : ""} · {STATUS[report.status]}
                </div>
                <h2 className="panel-title">{report.name}</h2>
              </div>
              <button className="btn btn-ghost ink btn-icon" onClick={onClose} title="Закрыть (Esc)">
                <Icon name="x" />
              </button>
            </div>
            <div className="panel-score">
              {report.status !== "in_progress" && (
                <span className={`grade xl g${report.grade}${report.pendingReview || undecided(report) ? " provisional" : ""}`}>{report.grade}</span>
              )}
              <span className="num">
                {formatScore(report.score)} / {count(report.maxScore, POINTS)} · {Math.round(report.percent)}%
              </span>
              {report.pendingReview && report.status !== "in_progress" && <span className="panel-note small warn-text">предварительно: есть непроверенные ответы</span>}
            </div>
            <div ref={activity} className="panel-activity">
              <ActivityFeed watch={report.watch} offline={offline && report.status === "in_progress"} />
              {report.warnings > 0 && (
                <span className="activity-indicator warn-text" title="Сколько раз учитель напоминал ученику («Проснись!») за этот урок">
                  Напоминаний учителя: {report.warnings}
                  {report.warningsShown != null && ` · показано на телефоне: ${report.warningsShown}`}
                </span>
              )}
              <p className="small muted">Скрытие страницы не доказывает списывание. При потере связи события могут поступить с задержкой.</p>
            </div>
            <LateAnswers report={report} onDecide={async (questionId, senderId, accept) => {
              try {
                await lateAnswerDecide(workId, participantId, questionId, senderId, accept, Math.max(0, ...report.late.map((l) => l.receivedAt)));
                await load();
              } catch (e) {
                setError(String(e));
              }
            }} />
            {report.questions.map((q) => (
              <div key={q.id} className="panel-q">
                <div className="panel-q-head">
                  {!(q.pending && report.status === "in_progress") && <VerdictMark q={q} />}
                  <span className="kicker" style={{ color: "var(--n700)" }}>
                    Вопрос {q.number}
                  </span>
                  <span className="num muted" style={{ marginLeft: "auto" }}>
                    {formatScore(q.earned)} / {formatScore(q.points)}
                    {!q.answered && " · без ответа"}
                  </span>
                </div>
                {q.text && <div className="panel-q-text"><MathText text={q.text} /></div>}
                {q.imageId && assetUrl && <img className="panel-img" src={assetUrl(report.workId, q.imageId)} alt="" />}
                {q.type === "essay" && q.answered && report.status !== "in_progress" && (
                  <EssayMark
                    key={`${q.id}-${q.review?.score ?? "none"}`}
                    max={q.points}
                    score={q.review?.score ?? null}
                    comment={q.review?.comment ?? ""}
                    onDirty={(dirty) => (dirty ? unsaved.current.add(q.id) : unsaved.current.delete(q.id))}
                    onSave={async (score, comment) => {
                      try {
                        await reviewAnswer(workId, participantId, q.id, score, comment || null);
                        onSaved?.();
                        await load();
                      } catch (e) {
                        setError(String(e));
                      }
                    }}
                  />
                )}
                <AnswerLines q={q} workId={report.workId} />
              </div>
            ))}
          </>
        )}
      </aside>
      {dialog}
    </>
  );
}

/** Пришли ответы после конца работы, и учитель ещё не решил, засчитать ли. */
const undecided = (r: AttemptReport) => r.late.some((l) => l.accepted === null);

/** Отметка вопроса: непроверенный развёрнутый ответ и часть баллов — не ошибка. */
function VerdictMark({ q }: { q: QuestionReport }) {
  const v = verdict(q);
  if (v === "partial" || v === "pending")
    return (
      <span className="small warn-text">
        {VERDICT_SIGN[v]} {VERDICT_TEXT[v]}
      </span>
    );
  return (
    <span className={v === "right" ? "ok-text" : "bad-text"}>
      <Icon name={v === "right" ? "check" : "x"} stroke={1.8} />
    </span>
  );
}

/** Ответ ученика и верный ответ — строки под текстом вопроса. */
function AnswerLines({ q, workId }: { q: QuestionReport; workId: string }) {
  const assetUrl = useAssetUrl();
  return (
    <>
      {reviewLines(q).map((line, i) => (
        <div key={i} className={`panel-opt ${line.state === "right" ? "ok-text" : line.state === "wrong" ? "bad-text" : "muted"}`}>
          <span className={line.note?.startsWith("ваш") || line.state === "wrong" ? "ring filled" : "ring"} />
          <span>
            <MathText text={line.text} />
          </span>
          {line.note && <span className="panel-note">{line.note}</span>}
        </div>
      ))}
      {q.options.map((o) => {
        const cls = o.correct ? "ok-text" : o.chosen ? "bad-text" : "muted";
        const note = o.chosen && o.correct ? "выбран · верный" : o.correct ? "верный" : o.chosen ? "выбран" : "";
        return (
          <div key={o.id} className={`panel-opt ${cls}`}>
            <span className={o.chosen ? "ring filled" : "ring"} />
            <span>
              <MathText text={o.text} />
              {o.imageId && assetUrl && <img className="panel-img small" src={assetUrl(workId, o.imageId)} alt="" />}
            </span>
            {note && <span className="panel-note">{note}</span>}
          </div>
        );
      })}
    </>
  );
}

/** «через 40 мин», «через 2 ч», «через 3 дн.» */
function delayText(ms: number) {
  const min = Math.max(1, Math.round(ms / 60_000));
  if (min < 60) return `через ${min} мин`;
  if (min < 48 * 60) return `через ${Math.round(min / 60)} ч`;
  return `через ${Math.round(min / 60 / 24)} дн.`;
}

/** Ответы, пришедшие после конца работы: на балл не влияют, пока учитель не решит. */
function LateAnswers({ report, onDecide }: { report: AttemptReport; onDecide: (questionId: string, senderId: string, accept: boolean) => Promise<void> }) {
  const [busy, setBusy] = useState(false);
  const [confirming, setConfirming] = useState<string | null>(null);
  if (!report.late.length) return null;
  const decide = ({ question, senderId }: AttemptReport["late"][number], accept: boolean) => {
    setBusy(true);
    setConfirming(null);
    onDecide(question.id, senderId, accept).finally(() => setBusy(false));
  };
  return (
    <section className="late-answers">
      <h3>Пришло после конца работы</h3>
      <p className="small muted">
        {report.status === "submitted"
          ? "Ученик уже сдал работу сам, а эти ответы прислал позже."
          : "Обычно так бывает, когда телефон был без связи в момент окончания."}{" "}
        Когда именно ученик ответил, программа не знает. В балл входят только ответы, которые вы засчитаете.
      </p>
      {report.late.map((l) => {
        const id = `${l.question.id}:${l.senderId}`; // на один вопрос могли ответить несколько телефонов
        const old = l.accepted === true ? undefined : report.questions.find((q) => q.id === l.question.id && q.answered);
        return (
          <div key={id} className="panel-q">
            <div className="panel-q-head">
              <span className="kicker">Вопрос {l.question.number}</span>
              <span className="num muted" style={{ marginLeft: "auto" }} title={new Date(l.receivedAt).toLocaleString("ru")}>
                {delayText(l.delayMs)}
                {l.question.type !== "essay" && ` · дал бы ${formatScore(l.question.earned)} / ${formatScore(l.question.points)}`}
              </span>
            </div>
            {l.oldPhone && <p className="small warn-text">Прислан телефоном, с которого ученика сбросили.{old && " Ответ в балле мог быть дан позже."}</p>}
            {l.afterReport ? (
              <p className="small warn-text">До этого ученик уже открывал разбор с верными ответами.</p>
            ) : (
              l.afterClassReport && <p className="small warn-text">К этому времени разбор с верными ответами уже был на телефонах класса.</p>
            )}
            <AnswerLines q={l.question} workId={report.workId} />
            {l.accepted === true ? (
              <p className="small muted">Вы засчитали этот ответ.</p>
            ) : confirming === id && old ? (
              <div className="late-actions" role="alert">
                <span className="small">
                  Заменить ответ, который сейчас в балле ({formatScore(old.earned)} / {formatScore(old.points)})?
                  {old.review && " Ваши балл и комментарий к нему пропадут."}
                  {!report.late.some((x) => x.accepted && x.question.id === l.question.id) && " Вернуть его будет нельзя."}
                </span>
                <button className="btn btn-secondary danger" disabled={busy} onClick={() => decide(l, true)}>Заменить</button>
                <button className="btn btn-ghost" onClick={() => setConfirming(null)}>Отмена</button>
              </div>
            ) : (
              <div className="late-actions">
                <button className="btn btn-primary" disabled={busy} onClick={() => (old ? setConfirming(id) : decide(l, true))}>
                  Засчитать
                </button>
                {l.accepted === null ? (
                  <button className="btn btn-secondary" disabled={busy} onClick={() => decide(l, false)}>Не засчитывать</button>
                ) : (
                  <span className="small muted">Не засчитан</span>
                )}
              </div>
            )}
          </div>
        );
      })}
    </section>
  );
}

/** Оценка развёрнутого ответа на месте: балл и комментарий. */
function EssayMark({
  max,
  score,
  comment,
  onDirty,
  onSave,
}: {
  max: number;
  score: number | null;
  comment: string;
  onDirty: (dirty: boolean) => void;
  onSave: (score: number | null, comment: string) => void;
}) {
  const [value, setValue] = useState(scoreText(score));
  const [text, setText] = useState(comment);
  const n = parseReviewScore(value, max);
  // «1.5» и «1,50» — тот же балл.
  const dirty = (n === null ? value.trim() !== scoreText(score) : n !== score) || text.trim() !== comment;
  useUnsaved(dirty);
  useEffect(() => {
    onDirty(dirty);
    return () => onDirty(false);
  }, [dirty]);
  return (
    <div className="essay-mark">
      <label className="meta-field">
        <span className="label">Балл из {String(max).replace(".", ",")}</span>
        <input className="input short num" inputMode="decimal" value={value} onChange={(e) => setValue(e.target.value)} />
      </label>
      <input className="input" placeholder="Комментарий" maxLength={1000} value={text} onChange={(e) => setText(e.target.value)} />
      <button className="btn btn-secondary" disabled={n === null} onClick={() => onSave(n, text.trim())}>
        Сохранить
      </button>
      {score !== null && (
        <button className="btn btn-ghost" onClick={() => onSave(null, "")}>
          Снять
        </button>
      )}
    </div>
  );
}
