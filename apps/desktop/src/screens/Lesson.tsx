import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import type { LessonMode, LessonView, Presence, RosterEntry, SchoolClass, Work } from "@testor/shared";
import { formatScore } from "@testor/shared";
import {
  classesList,
  lessonEnd,
  lessonStart,
  lessonView,
  participantRemove,
  workEnd,
  workExtend,
  workReleaseResults,
} from "../api";
import { AttemptDetail } from "../components/AttemptDetail";
import { QuestionStats } from "../components/QuestionStats";
import { useDialog } from "../components/Dialog";
import { LaunchWork } from "../components/LaunchWork";
import { QrPanel } from "../components/QrPanel";

/** Раздел «Урок»: начать урок, показать QR, видеть, кто подключился. */
export function Lesson({ onGoToClasses }: { onGoToClasses: () => void }) {
  const [view, setView] = useState<LessonView | null | undefined>(undefined);
  const [error, setError] = useState<string | null>(null);

  const load = () =>
    lessonView()
      .then(setView)
      .catch((e) => setError(String(e)));

  useEffect(() => {
    load();
    // Rust сообщает о любых изменениях в комнате; редкий опрос — на всякий случай.
    const unlisten = listen("lesson-changed", load);
    const timer = setInterval(load, 5000);
    return () => {
      clearInterval(timer);
      unlisten.then((f) => f());
    };
  }, []);

  if (view === undefined) return null;
  return (
    <div className="app lesson">
      {error && (
        <div className="alert" onClick={() => setError(null)}>
          {error}
        </div>
      )}
      {view ? (
        <ActiveLesson view={view} onChanged={load} onError={setError} />
      ) : (
        <StartLesson onStarted={load} onError={setError} onGoToClasses={onGoToClasses} />
      )}
    </div>
  );
}

function StartLesson({
  onStarted,
  onError,
  onGoToClasses,
}: {
  onStarted: () => void;
  onError: (e: string) => void;
  onGoToClasses: () => void;
}) {
  const [mode, setMode] = useState<LessonMode>("named");
  const [classes, setClasses] = useState<SchoolClass[]>([]);
  const [classId, setClassId] = useState<string>("");

  useEffect(() => {
    classesList()
      .then((list) => {
        setClasses(list);
        setClassId(list.find((c) => c.studentCount > 0)?.id ?? "");
        if (!list.some((c) => c.studentCount > 0)) setMode("open");
      })
      .catch((e) => onError(String(e)));
  }, []);

  const start = async () => {
    try {
      await lessonStart(mode, mode === "named" ? classId : null);
      onStarted();
    } catch (e) {
      onError(String(e));
    }
  };

  const canStart = mode === "open" || !!classId;

  return (
    <section className="start-lesson">
      <h2>Начать урок</h2>
      <p className="muted">
        Ученики подключатся по QR-коду и будут ждать. Работу вы запустите, когда класс будет готов, — и можете
        провести в одном уроке несколько работ.
      </p>

      <div className="mode-cards">
        <button className={mode === "named" ? "mode-card on" : "mode-card"} onClick={() => setMode("named")}>
          <b>Именной</b>
          <span className="muted">Ученик выбирает себя из списка класса. Видно, кто ещё не подключился.</span>
        </button>
        <button className={mode === "open" ? "mode-card on" : "mode-card"} onClick={() => setMode("open")}>
          <b>Открытый</b>
          <span className="muted">Ученик сам вводит фамилию и имя. Список класса не нужен.</span>
        </button>
      </div>

      {mode === "named" &&
        (classes.length === 0 ? (
          <p className="muted">
            Классов пока нет.{" "}
            <button className="linklike" onClick={onGoToClasses}>
              Создать класс
            </button>
          </p>
        ) : (
          <label className="class-select">
            Класс:&nbsp;
            <select value={classId} onChange={(e) => setClassId(e.target.value)}>
              <option value="" disabled>
                — выберите —
              </option>
              {classes.map((c) => (
                <option key={c.id} value={c.id} disabled={c.studentCount === 0}>
                  {c.name} {c.studentCount ? `(${c.studentCount})` : "— нет учеников"}
                </option>
              ))}
            </select>
          </label>
        ))}

      <button className="primary big" disabled={!canStart} onClick={start}>
        Начать урок
      </button>
    </section>
  );
}

const PRESENCE_LABEL: Record<Presence, string> = {
  online: "на связи",
  offline: "нет связи",
  absent: "не подключился",
};

function ActiveLesson({
  view,
  onChanged,
  onError,
}: {
  view: LessonView;
  onChanged: () => void;
  onError: (e: string) => void;
}) {
  const [dialog, ask] = useDialog();
  const [launchOpen, setLaunchOpen] = useState(false);
  const [detailOf, setDetailOf] = useState<string | null>(null);
  const { lesson, entries, work } = view;
  const count = (p: Presence) => entries.filter((e) => e.presence === p).length;
  const workRunning = !!work && work.endedAt === null;

  const end = async () => {
    const ok = await ask({
      title: "Завершить урок?",
      text: "Телефоны учеников покажут «Урок завершён». Для следующего урока ученикам нужно будет снова отсканировать QR-код.",
      buttons: [
        { id: "cancel", label: "Отмена" },
        { id: "end", label: "Завершить", kind: "danger" },
      ],
    });
    if (ok !== "end") return;
    try {
      await lessonEnd();
      onChanged();
    } catch (e) {
      onError(String(e));
    }
  };

  const reset = async (e: RosterEntry) => {
    if (!e.participantId) return;
    const ok = await ask({
      title: `Сбросить «${e.name}»?`,
      text: "Телефон, на котором выбрано это имя, вернётся к выбору имени, а само имя снова станет свободным. Используйте, если ученик ошибся или сменил телефон.",
      buttons: [
        { id: "cancel", label: "Отмена" },
        { id: "reset", label: "Сбросить", kind: "danger" },
      ],
    });
    if (ok !== "reset") return;
    try {
      await participantRemove(e.participantId);
      onChanged();
    } catch (err) {
      onError(String(err));
    }
  };

  return (
    <>
      <div className="lesson-head">
        <div>
          <h2>
            Урок{lesson.className ? ` — ${lesson.className}` : ""}
            <span className="lesson-mode">{lesson.mode === "named" ? "именной" : "открытый"}</span>
          </h2>
          <span className="muted">начат в {new Date(lesson.startedAt).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}</span>
        </div>
        <span className="spacer" />
        {!workRunning && (
          <button className="primary" onClick={() => setLaunchOpen(true)}>
            {work ? "Запустить следующую работу…" : "Запустить работу…"}
          </button>
        )}
        <button className="ghost danger" onClick={end}>
          Завершить урок
        </button>
      </div>

      {work && <WorkBar work={work} entries={entries} onChanged={onChanged} onError={onError} ask={ask} />}

      <QrPanel compact />

      <section>
        <div className="roster-head">
          <h2>Ученики</h2>
          <span className="pill online">на связи: {count("online")}</span>
          {count("offline") > 0 && <span className="pill offline">нет связи: {count("offline")}</span>}
          {lesson.mode === "named" && <span className="pill absent">не подключились: {count("absent")}</span>}
        </div>
        {entries.length === 0 ? (
          <p className="muted">Пока никто не подключился. Покажите классу QR-код.</p>
        ) : (
          <ul className="roster">
            {entries.map((e) => (
              <li
                key={e.participantId ?? e.studentId}
                className={`${e.presence}${work && e.progress ? " clickable" : ""}`}
                onClick={() => work && e.progress && setDetailOf(e.participantId)}
                title={work && e.progress ? "Открыть работу ученика" : undefined}
              >
                <span className="dot" title={PRESENCE_LABEL[e.presence]} />
                <span className="roster-name">{e.name}</span>
                {work && e.progress ? (
                  <ProgressCell work={work} entry={e} />
                ) : (
                  <span className="roster-status muted">{PRESENCE_LABEL[e.presence]}</span>
                )}
                {e.participantId && (
                  <button
                    className="icon-btn"
                    title="Сбросить: ученик выберет имя заново"
                    onClick={(ev) => {
                      ev.stopPropagation();
                      reset(e);
                    }}
                  >
                    ✕
                  </button>
                )}
              </li>
            ))}
          </ul>
        )}
      </section>
      {work && entries.some((e) => e.progress) && (
        <section>
          <h2>По вопросам</h2>
          <p className="muted small">Сколько учеников ответили верно. Нажмите на вопрос — увидите, какие варианты выбирали.</p>
          <QuestionStats workId={work.id} version={JSON.stringify(entries.map((e) => e.progress))} />
        </section>
      )}

      {detailOf && work && <AttemptDetail workId={work.id} participantId={detailOf} onClose={() => setDetailOf(null)} />}
      {launchOpen && (
        <LaunchWork
          onClose={() => setLaunchOpen(false)}
          onLaunched={() => {
            setLaunchOpen(false);
            onChanged();
          }}
        />
      )}
      {dialog}
    </>
  );
}

/** Прогресс ученика по работе: «3/10», «сдал · 7/10 б.». */
function ProgressCell({ work, entry }: { work: Work; entry: RosterEntry }) {
  const p = entry.progress!;
  if (p.status === "in_progress") {
    return (
      <span className="progress-cell">
        <span className="progress-bar">
          <span style={{ width: `${(100 * p.answered) / Math.max(1, work.questionCount)}%` }} />
        </span>
        <span className="muted">
          {p.answered}/{work.questionCount}
        </span>
      </span>
    );
  }
  return (
    <span className={p.status === "submitted" ? "progress-cell done" : "progress-cell closed"}>
      {p.status === "submitted" ? "сдал" : "время вышло"} · {formatScore(p.score ?? 0)}/{formatScore(work.maxScore)} б.
      {p.grade !== null && <span className={`grade-badge g${p.grade}`}>{p.grade}</span>}
    </span>
  );
}


/** Панель работы: название, таймер, сколько сдали, управление. */
function WorkBar({
  work,
  entries,
  onChanged,
  onError,
  ask,
}: {
  work: Work;
  entries: RosterEntry[];
  onChanged: () => void;
  onError: (e: string) => void;
  ask: ReturnType<typeof useDialog>[1];
}) {
  const running = work.endedAt === null;
  const started = entries.filter((e) => e.progress).length;
  const finished = entries.filter((e) => e.progress && e.progress.status !== "in_progress").length;
  const joined = entries.filter((e) => e.participantId).length;

  const end = async () => {
    const left = started - finished;
    const ok = await ask({
      title: "Завершить работу?",
      text:
        left > 0
          ? `Ещё не сдали: ${left}. Им засчитаются ответы, которые они успели дать.`
          : "Работа закроется для всех учеников.",
      buttons: [
        { id: "cancel", label: "Отмена" },
        { id: "end", label: "Завершить", kind: "danger" },
      ],
    });
    if (ok !== "end") return;
    try {
      await workEnd();
      onChanged();
    } catch (e) {
      onError(String(e));
    }
  };

  const release = async () => {
    const left = started - finished;
    if (left > 0) {
      const ok = await ask({
        title: "Открыть результаты сейчас?",
        text: `Ещё не сдали: ${left}. Сдавшие сразу увидят результат — остальные увидят свой, когда сдадут.`,
        buttons: [
          { id: "cancel", label: "Отмена" },
          { id: "open", label: "Открыть", kind: "primary" },
        ],
      });
      if (ok !== "open") return;
    }
    try {
      await workReleaseResults(work.id);
      onChanged();
    } catch (e) {
      onError(String(e));
    }
  };

  const extend = async (min: number) => {
    try {
      await workExtend(min);
      onChanged();
    } catch (e) {
      onError(String(e));
    }
  };

  return (
    <section className={running ? "workbar running" : "workbar"}>
      <div className="workbar-main">
        <div>
          <div className="muted small">{running ? "Идёт работа" : "Работа завершена"}</div>
          <b className="workbar-title">{work.title}</b>
        </div>
        {running && work.deadlineAt !== null && <Countdown deadlineAt={work.deadlineAt} />}
        <div className="workbar-stat">
          <b>
            {finished} из {joined}
          </b>
          <span className="muted small">сдали</span>
        </div>
        <span className="spacer" />
        {work.settings.results === "manual" &&
          (work.resultsReleasedAt ? (
            <span className="muted small">результаты открыты ученикам</span>
          ) : (
            <button className="primary" disabled={finished === 0} onClick={release} title="Ученики, сдавшие работу, увидят свой результат">
              Открыть результаты
            </button>
          ))}
        {running && work.deadlineAt !== null && (
          <button className="ghost" onClick={() => extend(5)} title="Добавить всем 5 минут">
            +5 мин
          </button>
        )}
        {running && (
          <button className="ghost danger" onClick={end}>
            Завершить работу
          </button>
        )}
      </div>
    </section>
  );
}

function Countdown({ deadlineAt }: { deadlineAt: number }) {
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), 500);
    return () => clearInterval(t);
  }, []);
  const left = Math.max(0, Math.ceil((deadlineAt - now) / 1000));
  const text = `${Math.floor(left / 60)}:${String(left % 60).padStart(2, "0")}`;
  return <div className={left <= 60 ? "countdown low" : "countdown"}>{left === 0 ? "время вышло" : text}</div>;
}
