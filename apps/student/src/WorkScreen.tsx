import { useEffect, useRef, useState } from "preact/hooks";
import {
  answerIsEmpty,
  passageGapIds,
  type Answer,
  type ClozeParts,
  type MatchingParts,
  type PublicQuestion,
  type WorkPayload,
} from "@testor/shared";
import { ApiError, assetUrl, workAnswer, workOpen, workSubmit } from "./api";
import { loadDrafts, saveDrafts } from "./drafts";
import { loadPending, stillPending, updatePending, type Answers } from "./pending";
import { safeStorage } from "./token";
import { Icon } from "./Icon";
import { MathText } from "./MathText";
import { setActivityQuestion } from "./useActivity";
import { QuestionInput } from "./QuestionInput";
import { useQuestionGuard, watermark } from "./questionGuard";

/** Работа не открылась: повторяем сами, всё реже. */
const OPEN_MIN_MS = 1000;
const OPEN_MAX_MS = 5000;
const SLOW_MS = 1500;
/** Как часто повторять отправку неотправленных ответов. */
const FLUSH_MS = 2000;

interface Props {
  token: string;
  name: string;
  /** Адрес, по которому телефон проверяет, есть ли у него интернет. */
  probeUrl: string | null;
  /** Дедлайн из состояния урока — меняется, когда учитель добавляет время. */
  deadlineAt: number | null;
  /** Разница «время программы − время телефона», мс. */
  clockOffset: number;
  /** Связь с программой учителя (для строки «ответы сохраняются»). */
  online: boolean;
  /** Вопросы на экране. */
  onOpened: (workId: string) => void;
  onFinished: () => void;
}

export function WorkScreen({ token, name, probeUrl, deadlineAt, clockOffset, online, onOpened, onFinished }: Props) {
  const [work, setWork] = useState<WorkPayload | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [slow, setSlow] = useState(false);
  const [answers, setAnswers] = useState<Answers>({});
  // Запрет перевыбора: выбор — черновик, «Ответить» закрепляет его в answers.
  const [drafts, setDrafts] = useState<Answers>({});
  /** Вопросы, где показан ответ, принятый раньше из другой вкладки, а не выбранный здесь; ученик его уже видел? */
  const [earlier, setEarlier] = useState<Record<string, "new" | "seen">>({});
  const [index, setIndex] = useState(0);
  const [confirmSubmit, setConfirmSubmit] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [submitError, setSubmitError] = useState<string | null>(null);

  // Очередь отправки: последний выбранный ответ по каждому вопросу.
  const pending = useRef<Answers>({});
  const [pendingCount, setPendingCount] = useState(0);
  const [syncFailed, setSyncFailed] = useState(false);
  const [answerErrors, setAnswerErrors] = useState<Record<string, string>>({});
  const rejected = useRef(new Set<string>());
  const alive = useRef(true);
  const controller = useRef<AbortController | null>(null);
  // Идущая отправка: новые вызовы ждут её, а не теряются.
  const flushing = useRef<Promise<void> | null>(null);
  // Ответ изменился во время отправки — после неё отправить ещё раз, сразу.
  const again = useRef(false);
  const workRef = useRef<WorkPayload | null>(null);

  useEffect(() => {
    alive.current = true;
    controller.current = new AbortController();
    let timer = 0;
    let delay = OPEN_MIN_MS;
    const open = () => workOpen(token, controller.current!.signal)
      .then((w) => {
        if (!alive.current) return;
        pending.current = loadPending(w.workId, token, safeStorage());
        setPendingCount(Object.keys(pending.current).length);
        // Неотправленные ответы новее сохранённых на сервере.
        setAnswers({ ...w.answers, ...pending.current });
        const saved = loadDrafts(w.workId, token, safeStorage());
        if (w.lockAnswers) setDrafts(saved);
        workRef.current = w;
        setWork(w);
        onOpened(w.workId); // Учёт уходов начинается сразу: ответ о состоянии может и не дойти.
        onFinished();
        flush();
      })
      .catch((e) => {
        if (!alive.current) return;
        // Работа уже сдана или завершена — пусть экран урока покажет актуальное состояние.
        const closed = e instanceof ApiError && e.closed;
        if (closed) onFinished();
        setLoadError(closed ? null : e instanceof Error ? e.message : String(e));
        timer = window.setTimeout(open, delay);
        delay = Math.min(delay * 2, OPEN_MAX_MS);
      });
    open();
    // Молчащая сеть отвечает ошибкой не скоро — пустым экран столько не держим.
    const slowTimer = window.setTimeout(() => setSlow(true), SLOW_MS);
    return () => { alive.current = false; clearTimeout(timer); clearTimeout(slowTimer); controller.current?.abort(); workRef.current = null; };
  }, [token]);

  // Учитель увидит, с какого вопроса ученик ушёл.
  const shownQuestion = work?.questions[index]?.id;
  useEffect(() => {
    setActivityQuestion(shownQuestion);
    return () => setActivityQuestion(undefined);
  }, [shownQuestion]);

  /** Отправить очередь ответов. Повторные вызовы во время отправки не теряются. */
  const flush = (): Promise<void> => {
    const w = workRef.current;
    if (!w) return Promise.resolve();
    if (flushing.current) {
      again.current = true;
      return flushing.current;
    }
    /** Ответ на вопрос, который уже есть у учителя; undefined — нет или не узнать. */
    const acceptedAnswer = async (qid: string): Promise<Answer | undefined> => {
      const saved = await workOpen(token, controller.current?.signal).catch(() => null);
      const answer = saved?.workId === w.workId ? saved.answers[qid] : undefined;
      return answerIsEmpty(answer) ? undefined : answer;
    };
    const run = async () => {
      let failed: unknown = null;
      do {
        again.current = false;
        failed = null;
        for (const [qid, ans] of Object.entries(pending.current)) {
          if (!alive.current) return;
          if (rejected.current.has(qid)) continue;
          if (!stillPending(w.workId, token, qid, ans, safeStorage())) {
            if (pending.current[qid] === ans) delete pending.current[qid];
            setPendingCount(Object.keys(pending.current).length);
            continue;
          }
          try {
            await workAnswer(token, qid, ans, w.workId, controller.current?.signal);
          } catch (e) {
            if (!alive.current) return;
            if (e instanceof ApiError && !e.retryable && !e.closed) {
              // При запрете перевыбора ответ мог раньше уйти из другой вкладки: показываем принятый,
              // а этот снимаем — иначе он навсегда встал бы на пути у «Сдать работу».
              const accepted = w.lockAnswers ? await acceptedAnswer(qid) : undefined;
              if (!alive.current) return;
              if (accepted !== undefined) {
                if (pending.current[qid] === ans) delete pending.current[qid];
                updatePending(w.workId, token, { sent: { [qid]: ans } }, safeStorage());
                setPendingCount(Object.keys(pending.current).length);
                setAnswers((a) => ({ ...a, [qid]: accepted }));
                setEarlier((prev) => ({ ...prev, [qid]: "new" }));
                continue;
              }
              if (pending.current[qid] === ans) {
                rejected.current.add(qid);
                setAnswerErrors((prev) => ({ ...prev, [qid]: e.message }));
              }
              continue;
            }
            // Сбой у учителя на одном вопросе не держит остальные ответы.
            if (e instanceof ApiError && e.status >= 500) { failed = e; continue; }
            throw e;
          }
          if (!alive.current) return;
          // Пока отправляли, ученик мог снова изменить ответ — тогда он остаётся в очереди.
          if (pending.current[qid] === ans) delete pending.current[qid];
          updatePending(w.workId, token, { sent: { [qid]: ans } }, safeStorage());
          setPendingCount(Object.keys(pending.current).length);
        }
      } while (alive.current && again.current);
      if (failed) throw failed;
      setSyncFailed(false);
    };
    flushing.current = run()
      .catch((e) => {
        if (!alive.current) return;
        // Время вышло или работа закрыта — сервер больше не примет ответы.
        if (e instanceof ApiError && e.closed) onFinished();
        else setSyncFailed(true);
      })
      .finally(() => {
        flushing.current = null;
      });
    return flushing.current;
  };

  useEffect(() => {
    if (!work) return;
    flush();
    const timer = window.setInterval(flush, FLUSH_MS);
    return () => clearInterval(timer);
  }, [work]);

  const openId = work?.questions[index]?.id;
  useEffect(() => {
    if (openId && earlier[openId] === "new") setEarlier((prev) => ({ ...prev, [openId]: "seen" }));
  }, [openId, earlier]);

  const questionRef = useRef<HTMLDivElement>(null);
  useQuestionGuard(questionRef, !!work);

  if (!work) {
    return loadError || slow ? (
      <div class="state" role="status">
        <div class={loadError ? "kicker bad" : "kicker"}>{loadError ?? "Ждём ответа"}</div>
        <h1>{loadError ? "Работа пока не открылась" : "Открываем работу"}</h1>
        <p class="lead">Не закрывайте страницу: телефон пробует снова сам, и вопросы появятся, как только получится.</p>
        <div class="dots" aria-hidden="true">
          <span />
          <span />
          <span />
        </div>
      </div>
    ) : (
      <div class="state" />
    );
  }

  const q = work.questions[index];
  const total = work.questions.length;
  const answeredCount = work.questions.filter((x) => !answerIsEmpty(answers[x.id])).length;

  const locked = work.lockAnswers;
  const isCommitted = (qid: string) => locked && !answerErrors[qid] && !answerIsEmpty(answers[qid]);
  /** Что показано: принятый ответ или (при запрете перевыбора) черновик. */
  const shown = (qid: string) => (locked && !isCommitted(qid) ? drafts[qid] ?? answers[qid] : answers[qid]);
  /** Ответ в очередь. Текст (`now = false`) уходит периодической отправкой, а не на каждую букву. */
  const send = (qid: string, answer: Answer, now = true) => {
    setAnswers((a) => ({ ...a, [qid]: answer }));
    pending.current = { ...pending.current, [qid]: answer };
    rejected.current.delete(qid);
    setAnswerErrors((prev) => { const next = { ...prev }; delete next[qid]; return next; });
    updatePending(work.workId, token, { added: { [qid]: answer } }, safeStorage());
    setPendingCount(Object.keys(pending.current).length);
    if (now) flush();
  };

  /** Ввод ответа: черновик (запрет перевыбора) или сразу в очередь. */
  const change = (qid: string, answer: Answer, now = true) => {
    // Пока работа сдаётся, ответы не меняются: новый ответ сервер уже не примет.
    if (submitting || isCommitted(qid)) return;
    if (locked) {
      const next = { ...drafts, [qid]: answer };
      setDrafts(next);
      saveDrafts(work.workId, token, { [qid]: answer }, safeStorage());
    } else send(qid, answer, now);
  };

  /** «Ответить» доступна, когда ответ полный: у соответствия выбраны все строки. */
  const canCommit = (question: PublicQuestion) => {
    const draft = drafts[question.id];
    if (answerIsEmpty(draft)) return false;
    if (question.type === "matching") {
      const left = (question.data as unknown as MatchingParts).left;
      const map = (draft ?? {}) as Record<string, string>;
      return left.every((l) => !!map[l.id]);
    }
    if (question.type === "cloze") {
      const map = (draft ?? {}) as Record<string, string>;
      const ids = passageGapIds((question.data as unknown as ClozeParts).passage);
      return ids.every((id) => !!map[id]?.trim());
    }
    return true;
  };

  /** Переход между вопросами: неотправленный текст уходит сразу. */
  const go = (i: number) => {
    flush();
    setIndex(i);
  };

  /** «Ответить» (запрет перевыбора): закрепить черновик и перейти к следующему неотвеченному. */
  const commit = () => {
    const draft = drafts[q.id];
    if (!canCommit(q)) return;
    send(q.id, draft);
    const nextOpen = work.questions.findIndex((x, i) => i > index && answerIsEmpty(answers[x.id]));
    if (nextOpen >= 0) go(nextOpen);
  };

  const submit = async () => {
    setSubmitting(true);
    setSubmitError(null);
    try {
      await flush();
      if (rejected.current.size) throw new Error("Есть непринятые ответы — исправьте отмеченные вопросы");
      if (Object.keys(pending.current).length) throw new Error("Не все ответы отправлены — проверьте связь с Wi‑Fi");
      await workSubmit(token, work.workId);
      onFinished();
    } catch (e) {
      if (e instanceof ApiError && e.closed) onFinished();
      setSubmitError(e instanceof Error ? e.message : String(e));
      // После удачной сдачи ответы остаются закрытыми, пока экран не сменится.
      setSubmitting(false);
    }
  };

  const image = (id: string | null) => (id ? <img class="q-img" src={assetUrl(work.workId, id)} alt="" loading="lazy" /> : null);

  /** Выбрано, но «Ответить» не нажато: учителю такой ответ не уходит. */
  const isDraft = (qid: string) => locked && !isCommitted(qid) && !answerIsEmpty(drafts[qid]);
  const unanswered = work.questions.map((x, i) => (!answerIsEmpty(answers[x.id]) || isDraft(x.id) ? 0 : i + 1)).filter(Boolean);
  const undecided = work.questions.map((x, i) => (isDraft(x.id) ? i + 1 : 0)).filter(Boolean);
  const isLast = index === total - 1;
  const replaced = work.questions.flatMap((x, i) => (earlier[x.id] === "new" ? [i + 1] : []));

  return (
    <div class="work">
      <p class="note small activity-notice">Во время работы учителю видны скрытия страницы и их длительность, в том числе при блокировке экрана, и окна поверх неё.{probeUrl && ` Ещё ему видно, если на телефоне есть интернет: для этого телефон обращается к ${probeUrl.split("/")[2]}, без имени и ответов.`}</p>
      <div class="work-head">
        <div class="work-meta">
          <span class="work-title">{work.title}</span>
          <Timer deadlineAt={deadlineAt} clockOffset={clockOffset} />
        </div>
        {/* До 6 вопросов — ячейки во всю ширину, больше — лента с прокруткой. */}
        <div
          class={total > 6 ? "qmap scroll" : "qmap"}
          style={total > 6 ? undefined : { gridTemplateColumns: `repeat(${total}, 1fr)` }}
          role="navigation"
          aria-label="Вопросы"
        >
          {work.questions.map((x, i) => (
            <button
              key={x.id}
              class={i === index ? "cur" : answerErrors[x.id] ? "answer-error" : !answerIsEmpty(answers[x.id]) ? "done" : ""}
              onClick={() => go(i)}
              aria-label={`Вопрос ${i + 1}${!answerIsEmpty(answers[x.id]) ? ", отвечен" : ""}`}
            >
              {i + 1}
            </button>
          ))}
        </div>
      </div>

      <div ref={questionRef} class="question">
        {work.watermark && <div class="watermark" aria-hidden="true" style={{ backgroundImage: watermark(name) }} />}
        <div class="kicker">
          Вопрос {index + 1} из {total}
        </div>
        {q.text && (
          <h2>
            <MathText text={q.text} />
          </h2>
        )}
        {image(q.imageId)}
        <div class="note">{HINT[q.type]}</div>
        <QuestionInput
          q={q}
          workId={work.workId}
          value={shown(q.id)}
          locked={submitting || isCommitted(q.id)}
          onChange={(answer, now) => change(q.id, answer, now)}
          onBlur={() => !locked && flush()}
        />
      </div>

      {answerErrors[q.id] && <p class="error-text" role="alert">Ответ не принят: {answerErrors[q.id]}</p>}

      {isCommitted(q.id) && (
        <div class="note small center-text locked-note">
          <Icon name="check" size={13} stroke={1.6} />{" "}
          {earlier[q.id] ? "Показан ваш прежний ответ: он принят раньше, изменить его нельзя" : "Ответ принят — изменить его нельзя"}
        </div>
      )}

      {isDraft(q.id) && !answerErrors[q.id] && (
        <div class="note small center-text">
          {canCommit(q)
            ? "Чтобы ответ засчитался, нажмите «Ответить». Потом изменить его нельзя."
            : `Чтобы ответ засчитался, заполните все ${q.type === "matching" ? "строки" : "пропуски"} и нажмите «Ответить».`}
        </div>
      )}

      <div class="work-foot">
        <div class={syncFailed || !online ? "sync off" : "sync"}>
          {syncFailed || !online ? (
            "Не удаётся отправить — ответы сохранены на телефоне и уйдут сами"
          ) : Object.keys(answerErrors).length ? (
            "Есть непринятые ответы — проверьте отмеченные вопросы"
          ) : replaced.length ? (
            `Засчитан ваш прежний ответ: ${replaced.length > 1 ? "вопросы" : "вопрос"} ${replaced.join(", ")}`
          ) : pendingCount ? (
            "Сохраняю…"
          ) : isDraft(q.id) ? (
            "Этот ответ ещё не отправлен"
          ) : (
            <>
              <Icon name="check" size={13} stroke={1.6} /> {locked ? "Отправленные ответы сохранены" : "Ответы сохраняются сами"}
            </>
          )}
        </div>
        <div class="nav-row">
          <button class="btn btn-secondary" disabled={index === 0} onClick={() => go(index - 1)}>
            <Icon name="back" size={18} /> Назад
          </button>
          {locked && !isCommitted(q.id) ? (
            <button class="btn btn-primary" disabled={submitting || !canCommit(q)} onClick={commit}>
              Ответить <Icon name="check" size={18} />
            </button>
          ) : isLast ? (
            <button class="btn btn-primary" onClick={() => setConfirmSubmit(true)}>
              Сдать работу
            </button>
          ) : (
            <button class="btn btn-primary" onClick={() => go(index + 1)}>
              Далее <Icon name="arrow" size={18} />
            </button>
          )}
        </div>
        {(!isLast || (locked && !isCommitted(q.id))) && (
          <button class="link foot-link" onClick={() => setConfirmSubmit(true)}>
            Сдать работу
          </button>
        )}
      </div>

      {confirmSubmit && (
        <div class="sheet-backdrop" onClick={(e) => e.target === e.currentTarget && setConfirmSubmit(false)}>
          <div class="sheet" role="dialog" aria-label="Сдать работу?">
            <div class="handle" />
            <div class="title-block">
              <div class="kicker">{work.title}</div>
              <h2>Сдать работу?</h2>
            </div>
            <div class="summary">
              <div class="summary-row">
                <span>Отвечено</span>
                <b>
                  {answeredCount} из {total}
                </b>
              </div>
              {unanswered.length > 0 && (
                <div class="summary-row warn">
                  <span>Без ответа</span>
                  <b>
                    {unanswered.length === 1 ? "вопрос" : "вопросы"} {unanswered.join(", ")}
                  </b>
                </div>
              )}
              {undecided.length > 0 && (
                <div class="summary-row warn">
                  <span>Не нажато «Ответить»</span>
                  <b>
                    {undecided.length === 1 ? "вопрос" : "вопросы"} {undecided.join(", ")}
                  </b>
                </div>
              )}
            </div>
            <p class="note">После сдачи изменить ответы будет нельзя.</p>
            {submitError && <p class="error-text">{submitError}</p>}
            <div class="buttons">
              <button class="btn btn-primary btn-block" disabled={submitting} onClick={submit}>
                {submitting ? "Отправляю…" : "Сдать работу"}
              </button>
              <button class="btn btn-secondary btn-block" style={{ height: 48, fontSize: 16 }} onClick={() => setConfirmSubmit(false)}>
                Вернуться к вопросам
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}

const HINT: Record<PublicQuestion["type"], string> = {
  cloze: "Заполните пропуски",
  essay: "Напишите развёрнутый ответ",
  matching: "Сопоставьте: для каждой строки выберите букву",
  ordering: "Расставьте по порядку кнопками ↑ ↓",
  single: "Выберите один ответ",
  truefalse: "Выберите один ответ",
  multiple: "Выберите все верные ответы",
  short: "Введите ответ",
};

/** Обратный отсчёт по времени программы учителя. */
function Timer({ deadlineAt, clockOffset }: { deadlineAt: number | null; clockOffset: number }) {
  const [now, setNow] = useState(() => Date.now() + clockOffset);
  useEffect(() => {
    const t = window.setInterval(() => setNow(Date.now() + clockOffset), 500);
    return () => clearInterval(t);
  }, [clockOffset]);

  if (deadlineAt === null) return null;
  const left = Math.max(0, Math.ceil((deadlineAt - now) / 1000));
  const mm = Math.floor(left / 60);
  const ss = String(left % 60).padStart(2, "0");
  const cls = left === 0 ? "timer over" : left <= 60 ? "timer low" : "timer";
  return (
    <span class={cls} role="timer" aria-label="Осталось времени">
      {left > 0 && <Icon name="clock" size={16} />}
      {left === 0 ? "Время вышло" : `${mm}:${ss}`}
    </span>
  );
}
