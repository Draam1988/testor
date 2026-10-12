import { useEffect, useRef, useState } from "preact/hooks";
import { answerChoice, answerIsEmpty, answerText, type Answer, type PublicQuestion, type WorkPayload } from "@testor/shared";
import { ApiError, assetUrl, workAnswer, workOpen, workSubmit } from "./api";
import { Icon } from "./Icon";
import { MathText } from "./MathText";

/** Как часто повторять отправку неотправленных ответов. */
const FLUSH_MS = 2000;

interface Props {
  token: string;
  /** Дедлайн из состояния урока — меняется, когда учитель добавляет время. */
  deadlineAt: number | null;
  /** Разница «время программы − время телефона», мс. */
  clockOffset: number;
  /** Связь с программой учителя (для строки «ответы сохраняются»). */
  online: boolean;
  onFinished: () => void;
}

type Answers = Record<string, Answer>;

// Неотправленные ответы переживают перезагрузку страницы и обрыв связи.
const pendingKey = (workId: string) => `testor.pending.${workId}`;

function loadPending(workId: string): Answers {
  try {
    return JSON.parse(localStorage.getItem(pendingKey(workId)) ?? "{}");
  } catch {
    return {};
  }
}

function savePending(workId: string, pending: Answers) {
  try {
    if (Object.keys(pending).length) localStorage.setItem(pendingKey(workId), JSON.stringify(pending));
    else localStorage.removeItem(pendingKey(workId));
  } catch {
    /* приватный режим — остаётся в памяти */
  }
}

export function WorkScreen({ token, deadlineAt, clockOffset, online, onFinished }: Props) {
  const [work, setWork] = useState<WorkPayload | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [answers, setAnswers] = useState<Answers>({});
  // Запрет перевыбора: выбор — черновик, «Ответить» закрепляет его в answers.
  const [drafts, setDrafts] = useState<Answers>({});
  const [index, setIndex] = useState(0);
  const [confirmSubmit, setConfirmSubmit] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [submitError, setSubmitError] = useState<string | null>(null);

  // Очередь отправки: последний выбранный ответ по каждому вопросу.
  const pending = useRef<Answers>({});
  const [pendingCount, setPendingCount] = useState(0);
  const [syncFailed, setSyncFailed] = useState(false);
  // Идущая отправка: новые вызовы ждут её, а не теряются.
  const flushing = useRef<Promise<void> | null>(null);
  // Ответ изменился во время отправки — после неё отправить ещё раз, сразу.
  const again = useRef(false);
  const workRef = useRef<WorkPayload | null>(null);

  useEffect(() => {
    workOpen(token)
      .then((w) => {
        pending.current = loadPending(w.workId);
        setPendingCount(Object.keys(pending.current).length);
        // Неотправленные ответы новее сохранённых на сервере.
        setAnswers({ ...w.answers, ...pending.current });
        workRef.current = w;
        setWork(w);
        flush();
      })
      .catch((e) => {
        // Работа уже сдана или завершена — пусть экран урока покажет актуальное состояние.
        if (e instanceof ApiError && /сдана|завершена/.test(e.message)) onFinished();
        else setLoadError(e instanceof Error ? e.message : String(e));
      });
  }, [token]);

  /** Отправить очередь ответов. Повторные вызовы во время отправки не теряются. */
  const flush = (): Promise<void> => {
    const w = workRef.current;
    if (!w) return Promise.resolve();
    if (flushing.current) {
      again.current = true;
      return flushing.current;
    }
    const run = async () => {
      do {
        again.current = false;
        for (const [qid, ans] of Object.entries(pending.current)) {
          await workAnswer(token, qid, ans);
          // Пока отправляли, ученик мог снова изменить ответ — тогда он остаётся в очереди.
          if (pending.current[qid] === ans) delete pending.current[qid];
          savePending(w.workId, pending.current);
          setPendingCount(Object.keys(pending.current).length);
        }
      } while (again.current || Object.keys(pending.current).length > 0);
      setSyncFailed(false);
    };
    flushing.current = run()
      .catch((e) => {
        // Время вышло или работа закрыта — сервер больше не примет ответы.
        if (e instanceof ApiError && /сдана|завершена|Время вышло/.test(e.message)) onFinished();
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

  if (loadError) {
    return (
      <div class="state">
        <div class="kicker bad">Ошибка</div>
        <h1>Не удалось открыть работу</h1>
        <p class="lead">{loadError}</p>
        <button class="btn btn-primary btn-block" onClick={() => location.reload()}>
          <Icon name="retry" size={18} /> Повторить
        </button>
      </div>
    );
  }
  if (!work) return <div class="state" />;

  const q = work.questions[index];
  const total = work.questions.length;
  const answeredCount = work.questions.filter((x) => !answerIsEmpty(answers[x.id])).length;

  const locked = work.lockAnswers;
  const isCommitted = (qid: string) => locked && !answerIsEmpty(answers[qid]);
  /** Что показано: принятый ответ или (при запрете перевыбора) черновик. */
  const shown = (qid: string) => (locked && answerIsEmpty(answers[qid]) ? drafts[qid] : answers[qid]);
  const selected = (qid: string) => answerChoice(shown(qid));
  const typed = (qid: string) => answerText(shown(qid));

  /** Ответ в очередь. Текст (`now = false`) уходит периодической отправкой, а не на каждую букву. */
  const send = (qid: string, answer: Answer, now = true) => {
    setAnswers((a) => ({ ...a, [qid]: answer }));
    pending.current = { ...pending.current, [qid]: answer };
    savePending(work.workId, pending.current);
    setPendingCount(Object.keys(pending.current).length);
    if (now) flush();
  };

  const choose = (question: PublicQuestion, optionId: string) => {
    if (isCommitted(question.id)) return;
    const current = selected(question.id);
    const next =
      question.type !== "multiple"
        ? [optionId]
        : current.includes(optionId)
          ? current.filter((id) => id !== optionId)
          : [...current, optionId];
    if (locked) setDrafts({ ...drafts, [question.id]: next });
    else send(question.id, next);
  };

  /** Переход между вопросами: неотправленный текст уходит сразу. */
  const go = (i: number) => {
    flush();
    setIndex(i);
  };

  /** «Ответить» (запрет перевыбора): закрепить черновик и перейти к следующему неотвеченному. */
  const commit = () => {
    const draft = drafts[q.id];
    if (answerIsEmpty(draft)) return;
    send(q.id, draft);
    const nextOpen = work.questions.findIndex((x, i) => i > index && answerIsEmpty(answers[x.id]));
    if (nextOpen >= 0) go(nextOpen);
  };

  const submit = async () => {
    setSubmitting(true);
    setSubmitError(null);
    try {
      await flush();
      if (Object.keys(pending.current).length) throw new Error("Не все ответы отправлены — проверьте связь с Wi‑Fi");
      await workSubmit(token);
      savePending(work.workId, {});
      onFinished();
    } catch (e) {
      setSubmitError(e instanceof Error ? e.message : String(e));
    } finally {
      setSubmitting(false);
    }
  };

  const image = (id: string | null) => (id ? <img class="q-img" src={assetUrl(work.workId, id)} alt="" loading="lazy" /> : null);

  const unanswered = work.questions.map((x, i) => (!answerIsEmpty(answers[x.id]) ? 0 : i + 1)).filter(Boolean);
  const isLast = index === total - 1;

  return (
    <div class="work">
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
              class={i === index ? "cur" : !answerIsEmpty(answers[x.id]) ? "done" : ""}
              onClick={() => go(i)}
              aria-label={`Вопрос ${i + 1}${!answerIsEmpty(answers[x.id]) ? ", отвечен" : ""}`}
            >
              {i + 1}
            </button>
          ))}
        </div>
      </div>

      <div class="question">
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
        {q.type === "short" ? (
          <input
            class={`short-input${isCommitted(q.id) ? " locked" : ""}`}
            type="text"
            inputMode="text"
            autoComplete="off"
            autoCapitalize="off"
            spellcheck={false}
            enterKeyHint="done"
            maxLength={200}
            placeholder={q.data.numeric ? "Число, например 0,5 или 1/2" : "Ваш ответ"}
            readOnly={isCommitted(q.id)}
            value={typed(q.id)}
            onInput={(e) => {
              const text = (e.target as HTMLInputElement).value;
              if (locked) setDrafts({ ...drafts, [q.id]: text });
              else send(q.id, text, false);
            }}
            onBlur={() => !locked && flush()}
          />
        ) : (
          <div class="options">
            {q.options.map((o, i) => {
              const on = selected(q.id).includes(o.id);
              return (
                <button
                  key={o.id}
                  class={`opt${on ? " on" : ""}${isCommitted(q.id) ? " locked" : ""}`}
                  aria-disabled={isCommitted(q.id)}
                  role={q.type !== "multiple" ? "radio" : "checkbox"}
                  aria-checked={on}
                  onClick={() => choose(q, o.id)}
                >
                  <span class={q.type !== "multiple" ? "mark radio" : "mark"}>
                    {on && (q.type !== "multiple" ? <span class="dot" /> : <Icon name="check" size={13} stroke={2.2} />)}
                  </span>
                  <span class="opt-body">
                    <MathText text={o.text} />
                    {image(o.imageId)}
                  </span>
                  <span class="opt-letter">{LETTERS[i] ?? ""}</span>
                </button>
              );
            })}
          </div>
        )}
      </div>

      {isCommitted(q.id) && (
        <div class="note small center-text locked-note">
          <Icon name="check" size={13} stroke={1.6} /> Ответ принят — изменить его нельзя
        </div>
      )}

      <div class="work-foot">
        <div class={syncFailed || !online ? "sync off" : "sync"}>
          {syncFailed || !online ? (
            "Нет связи — ответы сохранены на телефоне и отправятся сами"
          ) : pendingCount ? (
            "Сохраняю…"
          ) : (
            <>
              <Icon name="check" size={13} stroke={1.6} /> Ответы сохраняются сами
            </>
          )}
        </div>
        <div class="nav-row">
          <button class="btn btn-secondary" disabled={index === 0} onClick={() => go(index - 1)}>
            <Icon name="back" size={18} /> Назад
          </button>
          {locked && !isCommitted(q.id) ? (
            <button class="btn btn-primary" disabled={answerIsEmpty(drafts[q.id])} onClick={commit}>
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
  single: "Выберите один ответ",
  truefalse: "Выберите один ответ",
  multiple: "Выберите все верные ответы",
  short: "Введите ответ",
};

/** Буквы вариантов ответа. */
const LETTERS = "АБВГДЕЖЗИКЛМН";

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
