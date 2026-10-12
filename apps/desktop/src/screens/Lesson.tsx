import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import type { LessonMode, LessonView, Presence, RosterEntry, SchoolClass } from "@testor/shared";
import { classesList, lessonEnd, lessonStart, lessonView, participantRemove } from "../api";
import { useDialog } from "../components/Dialog";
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
  const { lesson, entries } = view;
  const count = (p: Presence) => entries.filter((e) => e.presence === p).length;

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
        <button className="primary" disabled title="Появится на следующем шаге">
          Запустить работу…
        </button>
        <button className="ghost danger" onClick={end}>
          Завершить урок
        </button>
      </div>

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
              <li key={e.participantId ?? e.studentId} className={e.presence}>
                <span className="dot" title={PRESENCE_LABEL[e.presence]} />
                <span className="roster-name">{e.name}</span>
                <span className="roster-status muted">{PRESENCE_LABEL[e.presence]}</span>
                {e.participantId && (
                  <button className="icon-btn" title="Сбросить: ученик выберет имя заново" onClick={() => reset(e)}>
                    ✕
                  </button>
                )}
              </li>
            ))}
          </ul>
        )}
      </section>
      {dialog}
    </>
  );
}
