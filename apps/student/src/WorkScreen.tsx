import { useEffect, useRef, useState } from "preact/hooks";
import type { PublicQuestion, WorkPayload } from "@testor/shared";
import { ApiError, assetUrl, workAnswer, workOpen, workSubmit } from "./api";

/** Как часто повторять отправку неотправленных ответов. */
const FLUSH_MS = 2000;

interface Props {
  token: string;
  /** Дедлайн из состояния урока — меняется, когда учитель добавляет время. */
  deadlineAt: number | null;
  /** Разница «время программы − время телефона», мс. */
  clockOffset: number;
  onFinished: () => void;
}

type Answers = Record<string, string[]>;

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

export function WorkScreen({ token, deadlineAt, clockOffset, onFinished }: Props) {
  const [work, setWork] = useState<WorkPayload | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [answers, setAnswers] = useState<Answers>({});
  const [index, setIndex] = useState(0);
  const [confirmSubmit, setConfirmSubmit] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [submitError, setSubmitError] = useState<string | null>(null);

  // Очередь отправки: последний выбранный ответ по каждому вопросу.
  const pending = useRef<Answers>({});
  const [pendingCount, setPendingCount] = useState(0);
  const [syncFailed, setSyncFailed] = useState(false);
  const flushing = useRef(false);

  useEffect(() => {
    workOpen(token)
      .then((w) => {
        pending.current = loadPending(w.workId);
        setPendingCount(Object.keys(pending.current).length);
        // Неотправленные ответы новее сохранённых на сервере.
        setAnswers({ ...w.answers, ...pending.current });
        setWork(w);
        flush();
      })
      .catch((e) => {
        // Работа уже сдана или завершена — пусть экран урока покажет актуальное состояние.
        if (e instanceof ApiError && /сдана|завершена/.test(e.message)) onFinished();
        else setLoadError(e instanceof Error ? e.message : String(e));
      });
  }, [token]);

  const flush = async () => {
    if (flushing.current || !work) return;
    flushing.current = true;
    try {
      for (const [qid, ids] of Object.entries(pending.current)) {
        await workAnswer(token, qid, ids);
        // Пока отправляли, ученик мог снова изменить ответ — тогда он остаётся в очереди.
        if (pending.current[qid] === ids) delete pending.current[qid];
        savePending(work.workId, pending.current);
        setPendingCount(Object.keys(pending.current).length);
      }
      setSyncFailed(false);
    } catch (e) {
      // Время вышло или работа закрыта — сервер больше не примет ответы.
      if (e instanceof ApiError && /сдана|завершена|Время вышло/.test(e.message)) onFinished();
      else setSyncFailed(true);
    } finally {
      flushing.current = false;
    }
  };

  useEffect(() => {
    if (!work) return;
    flush();
    const timer = window.setInterval(flush, FLUSH_MS);
    return () => clearInterval(timer);
  }, [work]);

  if (loadError) {
    return (
      <div class="card error">
        <h2>Не удалось открыть работу</h2>
        <p class="muted">{loadError}</p>
        <button onClick={() => location.reload()}>Повторить</button>
      </div>
    );
  }
  if (!work) return <p class="muted center">Открываю работу…</p>;

  const q = work.questions[index];
  const total = work.questions.length;
  const answeredCount = work.questions.filter((x) => answers[x.id]?.length).length;

  const choose = (question: PublicQuestion, optionId: string) => {
    const current = answers[question.id] ?? [];
    const next =
      question.type === "single"
        ? [optionId]
        : current.includes(optionId)
          ? current.filter((id) => id !== optionId)
          : [...current, optionId];
    setAnswers({ ...answers, [question.id]: next });
    pending.current = { ...pending.current, [question.id]: next };
    savePending(work.workId, pending.current);
    setPendingCount(Object.keys(pending.current).length);
    flush();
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

  return (
    <div class="work">
      <div class="work-top">
        <span class="work-title">{work.title}</span>
        <Timer deadlineAt={deadlineAt} clockOffset={clockOffset} />
      </div>

      <div class="qmap" role="navigation" aria-label="Вопросы">
        {work.questions.map((x, i) => (
          <button
            key={x.id}
            class={[i === index && "cur", answers[x.id]?.length && "done"].filter(Boolean).join(" ")}
            onClick={() => setIndex(i)}
            aria-label={`Вопрос ${i + 1}${answers[x.id]?.length ? ", отвечен" : ""}`}
          >
            {i + 1}
          </button>
        ))}
      </div>

      <div class="question">
        <div class="q-num">
          Вопрос {index + 1} из {total}
        </div>
        {q.text && <div class="q-text">{q.text}</div>}
        {image(q.imageId)}
        <div class="q-hint">{q.type === "single" ? "Выберите один ответ" : "Выберите все верные ответы"}</div>
        <div class="options">
          {q.options.map((o) => {
            const on = (answers[q.id] ?? []).includes(o.id);
            return (
              <button
                key={o.id}
                class={on ? "opt on" : "opt"}
                role={q.type === "single" ? "radio" : "checkbox"}
                aria-checked={on}
                onClick={() => choose(q, o.id)}
              >
                <span class={q.type === "single" ? "mark radio" : "mark"}>{on && (q.type === "single" ? "●" : "✓")}</span>
                <span class="opt-body">
                  {o.text}
                  {image(o.imageId)}
                </span>
              </button>
            );
          })}
        </div>
      </div>

      <div class="sync">
        {syncFailed
          ? "Нет связи — ответы сохранены на телефоне и отправятся, когда связь появится"
          : pendingCount
            ? "Сохраняю…"
            : "Ответы сохранены"}
      </div>

      <div class="work-nav">
        <button disabled={index === 0} onClick={() => setIndex(index - 1)}>
          Назад
        </button>
        {index < total - 1 ? (
          <button class="primary" onClick={() => setIndex(index + 1)}>
            Далее
          </button>
        ) : (
          <button class="primary" onClick={() => setConfirmSubmit(true)}>
            Сдать работу
          </button>
        )}
      </div>
      {index < total - 1 && (
        <button class="link finish-early" onClick={() => setConfirmSubmit(true)}>
          Сдать работу
        </button>
      )}

      {confirmSubmit && (
        <div class="sheet-backdrop" onClick={(e) => e.target === e.currentTarget && setConfirmSubmit(false)}>
          <div class="sheet">
            <h2>Сдать работу?</h2>
            <p>
              Отвечено: <b>{answeredCount}</b> из {total}.
            </p>
            {answeredCount < total && (
              <p class="warn-text">
                Без ответа: {work.questions.filter((x) => !answers[x.id]?.length).map((x) => work.questions.indexOf(x) + 1).join(", ")}
              </p>
            )}
            <p class="muted small">После сдачи изменить ответы будет нельзя.</p>
            {submitError && <p class="error-text">{submitError}</p>}
            <div class="buttons">
              <button class="primary" disabled={submitting} onClick={submit}>
                {submitting ? "Отправляю…" : "Сдать"}
              </button>
              <button class="secondary" onClick={() => setConfirmSubmit(false)}>
                Вернуться к вопросам
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}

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
      {left === 0 ? "Время вышло" : `${mm}:${ss}`}
    </span>
  );
}
