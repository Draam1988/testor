import { ActivityIndicator } from "../components/ActivityIndicator";
import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  formatScore,
  type LessonMode,
  type LessonView,
  type Presence,
  type RoomCode,
  type RosterEntry,
  type SchoolClass,
  type Work,
} from "@testor/shared";
import {
  classesList,
  lessonEnd,
  lessonNewCode,
  lessonStart,
  lessonView,
  participantRemove,
  participantWakeUp,
  roomCodesList,
  workEnd,
  workExtend,
  workNewCode,
  workReleaseResults,
} from "../api";
import { AttemptDetail } from "../components/AttemptDetail";
import { useDialog } from "../components/Dialog";
import { Icon } from "../components/Icon";
import { LaunchWork } from "../components/LaunchWork";
import { ConnectBlock, ConnectLine, QrOverlay, useConnection } from "../components/QrPanel";
import { LoadError } from "../components/LoadError";
import { QuestionStats } from "../components/QuestionStats";
import { ReviewDialog } from "../components/ReviewDialog";
import { givesReview } from "../model";
import { internetText } from "../watchText";
import { count, POINTS, STUDENTS, STUDENTS_GEN } from "../text";

/** Раздел «Урок»: начать урок, показать QR, видеть, кто подключился, вести работу. */
export function Lesson({ onGoToClasses, onGoToCodes }: { onGoToClasses: () => void; onGoToCodes: () => void }) {
  const [view, setView] = useState<LessonView | null | undefined>(undefined);
  const [error, setError] = useState<string | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  // Номер обновления: сводка по вопросам перечитывается при каждом изменении в комнате
  // (перевыбор ответа не меняет число отвеченных, но меняет статистику вариантов).
  const [rev, setRev] = useState(0);

  // Чтения идут по одному: под нагрузкой они копились бы и отнимали сервер у телефонов.
  // Просьба во время чтения — ещё одно чтение после него, сколько бы их ни пришло.
  const running = useRef<Promise<void> | null>(null);
  const next = useRef<Promise<void> | null>(null);
  const load = (): Promise<void> => {
    if (running.current) return (next.current ??= running.current.then(() => ((next.current = null), load())));
    return (running.current = lessonView()
      .then((v) => {
        setView(v);
        setLoadError(null);
        setRev((r) => r + 1);
      })
      .catch((e) => setLoadError(String(e)))
      .finally(() => (running.current = null)));
  };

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

  if (view === undefined)
    return loadError && (
      <div className="page">
        <LoadError error={loadError} onRetry={load} />
      </div>
    );
  const errorBox = (error || loadError) && (
    <>
      <LoadError error={loadError} onRetry={load} stale />
      {error && (
        <div className="alert" onClick={() => setError(null)}>
          {error}
        </div>
      )}
    </>
  );
  return view ? (
    <ActiveLesson key={view.lesson.id} view={view} rev={rev} onChanged={load} onError={setError} errorBox={errorBox} />
  ) : (
    <StartLesson onStarted={load} onError={setError} onGoToClasses={onGoToClasses} onGoToCodes={onGoToCodes} errorBox={errorBox} />
  );
}

/** T08: начать урок. */
function StartLesson({
  onStarted,
  onError,
  onGoToClasses,
  onGoToCodes,
  errorBox,
}: {
  onStarted: () => void;
  onError: (e: string) => void;
  onGoToClasses: () => void;
  onGoToCodes: () => void;
  errorBox: React.ReactNode;
}) {
  const [mode, setMode] = useState<LessonMode>("named");
  const [classes, setClasses] = useState<SchoolClass[] | null>(null);
  const [classId, setClassId] = useState<string>("");
  const [codes, setCodes] = useState<RoomCode[] | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [roomCodeId, setRoomCodeId] = useState<string>("");

  const load = async () => {
    try {
      const [list, codes] = await Promise.all([classesList(), roomCodesList()]);
      setClasses(list);
      setCodes(codes);
      setLoadError(null);
      setClassId(list.find((c) => c.studentCount > 0)?.id ?? "");
      if (!list.some((c) => c.studentCount > 0)) setMode("open");
    } catch (e) {
      setLoadError(String(e));
    }
  };
  useEffect(() => {
    load();
  }, []);

  const start = async () => {
    try {
      await lessonStart(mode, mode === "named" ? classId : null, roomCodeId || null);
      onStarted();
    } catch (e) {
      onError(String(e));
    }
  };

  const canStart = mode === "open" || !!classId;
  const card = (m: LessonMode, title: string, text: string) => (
    <button className={mode === m ? "mode-card on" : "mode-card"} onClick={() => setMode(m)} role="radio" aria-checked={mode === m}>
      <span className="mode-card-head">
        <span className={mode === m ? "mode-dot on" : "mode-dot"} />
        {title}
      </span>
      <span className="mode-card-text">{text}</span>
    </button>
  );

  return (
    <div className="start-lesson">
      <div className="title-block">
        <div className="kicker">Урок</div>
        <h1 className="start-title">Начать урок</h1>
      </div>
      <p className="start-text">
        Ученики подключатся по QR-коду и будут ждать. Работу вы запустите, когда класс будет готов; в одном уроке можно
        провести несколько работ.
      </p>
      {errorBox}
      <LoadError error={loadError} onRetry={load} />
      <div className="mode-cards" role="radiogroup" aria-label="Режим урока">
        {card("named", "Именной", "Ученик выбирает себя из списка класса. Видно, кто ещё не подключился.")}
        {card("open", "Открытый", "Ученик сам вводит фамилию и имя. Список класса не нужен.")}
      </div>
      {mode === "named" && classes &&
        (classes.length === 0 ? (
          <p className="muted">
            Классов пока нет.{" "}
            <button className="link" onClick={onGoToClasses}>
              Создать класс
            </button>
          </p>
        ) : (
          <label className="class-pick">
            <span className="label">Класс</span>
            <select className="select" value={classId} onChange={(e) => setClassId(e.target.value)}>
              <option value="" disabled>
                — выберите —
              </option>
              {classes.map((c) => (
                <option key={c.id} value={c.id} disabled={c.studentCount === 0}>
                  {c.name} · {c.studentCount ? count(c.studentCount, STUDENTS) : "нет учеников"}
                </option>
              ))}
            </select>
          </label>
        ))}
      {codes && <div className="hr" />}
      {!codes ? null : codes.length > 0 ? (
        <label className="class-pick">
          <span className="label">Код подключения</span>
          <select className="select" value={roomCodeId} onChange={(e) => setRoomCodeId(e.target.value)}>
            <option value="">Случайный — новый код для этого урока</option>
            {codes.map((rc) => (
              <option key={rc.id} value={rc.id}>
                {rc.label} · {rc.code} — постоянный (напечатанный плакат)
              </option>
            ))}
          </select>
        </label>
      ) : (
        <p className="muted small">
          Плакат с QR в кабинете?{" "}
          <button className="link" onClick={onGoToCodes}>
            Создайте код кабинета
          </button>{" "}
          — и ученики будут сканировать его, не подходя к компьютеру.
        </p>
      )}
      <div className="hr" />
      <button className="btn btn-primary btn-lg" style={{ alignSelf: "flex-start" }} disabled={!canStart} onClick={start}>
        Начать урок <Icon name="arrow" />
      </button>
    </div>
  );
}

const PRESENCE_LABEL: Record<Presence, string> = {
  online: "на связи",
  offline: "нет связи",
  absent: "не подключился",
};

/** Уже закончил работу: сдал сам или закрыта по времени. */
const isDone = (e: RosterEntry) => !!e.progress && e.progress.status !== "in_progress";
/** Не на связи: потерял связь или не подключался. */
const isAway = (e: RosterEntry) => e.presence !== "online";

/** Кого скрывать из списка учеников. */
type Hide = { done: boolean; away: boolean };

/** T09, T12–T14: идущий урок. */
function ActiveLesson({
  view,
  rev,
  onChanged,
  onError,
  errorBox,
}: {
  view: LessonView;
  rev: number;
  onChanged: () => void;
  onError: (e: string) => void;
  errorBox: React.ReactNode;
}) {
  const [dialog, ask] = useDialog();
  const [launchOpen, setLaunchOpen] = useState(false);
  const [detailOf, setDetailOf] = useState<{ workId: string; participantId: string } | null>(null);
  const [statsId, setStatsId] = useState<string | null>(null);
  // «По вопросам» разворачивается по кнопке: половину экрана сводка занимает, только когда она нужна.
  const [statsOpen, setStatsOpen] = useState(false);
  // Учителю видны те, кто ещё работает: сдавших и потерявших связь можно убрать из списка.
  // Порядок — серверный (по алфавиту), список только фильтруется.
  const [hide, setHide] = useState<Hide>({ done: false, away: false });
  const { lesson, works, entries } = view;
  const shown = entries.filter((e) => !(hide.done && isDone(e)) && !(hide.away && isAway(e)));
  const running = works.filter((w) => w.endedAt === null);
  // Одна работа на пульте — её панель (таймер, «сдали», кнопки) стоит в правой колонке; несколько — полосами выше.
  const single = works.length === 1;
  const sideCol = single || statsOpen;
  const workOf = (e: RosterEntry) => works.find((w) => w.id === e.workId);
  // Сводка по вопросам — по одной работе; если их несколько, учитель выбирает.
  const statsWork = works.find((w) => w.id === statsId) ?? running[0] ?? works[works.length - 1];
  const n = (p: Presence) => entries.filter((e) => e.presence === p).length;
  const started = new Date(lesson.startedAt).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  const qrKicker = `${lesson.className ? `Урок ${lesson.className}` : "Урок"} · подключайтесь`;

  const end = async () => {
    // Разбор отдаётся только в уроке: не открывшийся до его конца ученики не увидят вовсе.
    const unseen = running.some((w) => givesReview(w) && w.settings.reviewAfterEnd);
    const ok = await ask({
      title: "Завершить урок?",
      text:
        (unseen
          ? "Ученики ещё не видели разбор с верными ответами: он открывается, когда закончится работа. Чтобы они его посмотрели, сначала завершите работу, а урок — позже. "
          : works.some(givesReview)
            ? "Разбор с верными ответами на телефонах закроется. "
            : "") +
        "Телефоны учеников покажут «Урок завершён». Для следующего урока ученикам нужно будет снова отсканировать QR-код.",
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

  const newCode = async () => {
    const ok = await ask({
      title: "Создать новый QR-код?",
      text: "Уже подключённые ученики останутся в уроке. Старый QR — например, сфотографированный или отправленный в чат — перестанет пускать в урок. Если урок начат с кода кабинета, напечатанный плакат снова заработает при следующем уроке с этим кодом.",
      buttons: [
        { id: "cancel", label: "Отмена" },
        { id: "new", label: "Новый QR", kind: "primary" },
      ],
    });
    if (ok !== "new") return;
    try {
      await lessonNewCode();
      onChanged();
    } catch (e) {
      onError(String(e));
    }
  };

  const reset = async (e: RosterEntry) => {
    if (!e.participantId) return;
    const finished = !!e.progress && e.progress.status !== "in_progress";
    const ok = await ask({
      title: `Сбросить «${e.name}»?`,
      text: !e.progress ? (
        "Телефон, на котором выбрано это имя, вернётся к выбору имени, а само имя снова станет свободным. Используйте, если ученик ошибся или сменил телефон."
      ) : (
        <>
          <p>
            Телефон вернётся к выбору имени.{" "}
            {finished ? "Работа уже сдана." : "Работа начата."} Она перейдёт тому, кто следующим выберет это имя, — проследите, чтобы его выбрал тот же ученик.
          </p>
          {view.works.length > 1 && <p>Прежние законченные работы урока при сбросе перейдут вместе с именем, а если начать заново — останутся в итогах отдельно.</p>}
          <p>
            Если под этим именем писал другой, начните заново: работа{finished && e.progress.score !== null ? ` и ${count(e.progress.score, POINTS)}` : ""} в итоги не войдёт, вернуть её будет нельзя.
          </p>
        </>
      ),
      buttons: e.progress
        ? [
            { id: "cancel", label: "Отмена" },
            { id: "restart", label: "Начать заново", kind: "danger" },
            { id: "reset", label: "Сбросить", kind: "primary" },
          ]
        : [
            { id: "cancel", label: "Отмена" },
            { id: "reset", label: "Сбросить", kind: "danger" },
          ],
    });
    if (ok !== "reset" && ok !== "restart") return;
    try {
      await participantRemove(e.participantId, ok === "restart" ? e.workId ?? null : null);
      onChanged();
    } catch (err) {
      onError(String(err));
    }
  };

  /** «Проснись!» — телефон ученика показывает «ВНИМАНИЕ» пару секунд; счётчик предупреждений обновляется сразу. */
  const wake = async (e: RosterEntry) => {
    if (!e.participantId) return;
    try {
      await participantWakeUp(e.participantId);
      onChanged();
    } catch (err) {
      onError(String(err));
    }
  };

  const students = (
    <div className="students">
      <div className="section-head">
        Ученики
        <span className="counts">
          <span>
            <span className="sdot online" /> на связи <b className="num">{n("online")}</b>
          </span>
          {n("offline") > 0 && (
            <span>
              <span className="sdot offline" /> нет связи <b className="num">{n("offline")}</b>
            </span>
          )}
          {works.length === 0 && entries.length > 0 && (
            <span title="Ученик сам подтверждает на телефоне: авиарежим и Wi‑Fi включены, экран не гаснет. Программа проверить это не может.">
              готовы <b className="num">{entries.filter((e) => e.ready && e.presence === "online").length}</b>
            </span>
          )}
          {lesson.mode === "named" && (
            <span>
              <span className="sdot" /> не подключились <b className="num">{n("absent")}</b>
            </span>
          )}
        </span>
      </div>
      {view.internet && view.internet.of > 0 && running.length > 0 && (
        <p
          className={`lesson-internet small ${internetText(view.internet).tone === "bad" ? "bad-text" : "muted"}`}
          title="Интернет у многих может значить, что он есть в самой сети или класс не включил авиарежим. Не замечен — ещё не значит, что его нет."
        >
          {internetText(view.internet).text}
        </p>
      )}
      {entries.length > 0 && (
        <div className="roster-filters" role="group" aria-label="Скрыть из списка">
          {(
            [
              ["done", "сдавших", entries.filter(isDone).length],
              ["away", "не на связи", entries.filter(isAway).length],
            ] as [keyof Hide, string, number][]
          ).map(([k, label, n]) => (
            <button key={k} className={hide[k] ? "on" : ""} aria-pressed={hide[k]} onClick={() => setHide((h) => ({ ...h, [k]: !h[k] }))}>
              Скрыть {label} <b className="num">{n}</b>
            </button>
          ))}
        </div>
      )}
      {entries.length === 0 ? (
        <p className="empty-note">Пока никто не подключился. Покажите классу QR-код.</p>
      ) : shown.length === 0 ? (
        <p className="empty-note">
          Все ученики скрыты.{" "}
          <button className="link" onClick={() => setHide({ done: false, away: false })}>
            Показать всех
          </button>
        </p>
      ) : (
        <div className={works.length ? "roster compact" : "roster"}>
          {shown.map((e) => {
            const work = workOf(e);
            const clickable = !!work && !!e.progress;
            return (
              <div
                key={e.participantId ?? e.studentId}
                className={`roster-row ${e.presence}${clickable ? " clickable" : ""}`}
                onClick={() => clickable && e.participantId && setDetailOf({ workId: work.id, participantId: e.participantId })}
                title={clickable ? "Открыть работу ученика" : undefined}
              >
                <span className={`sdot ${e.presence === "absent" ? "" : e.presence}`} />
                <span className="roster-name" title={e.name}>
                  {e.name}
                  {works.length > 1 && work && <span className="roster-work"> · {work.title}</span>}
                </span>
                <span className="roster-status">
                  {work && e.progress ? <Progress work={work} entry={e} /> : `${PRESENCE_LABEL[e.presence]}${e.ready && e.presence === "online" ? " · всё готово" : ""}`}
                  {e.participantId && (
                    <button
                      className={`btn btn-icon roster-reset${e.warnings > 0 ? " warned" : ""}`}
                      title={
                        e.warnings
                          ? `Проснись! — отправлено: ${e.warnings}, ${e.warningsShown === null ? "" : `телефон сообщил о показе: ${e.warningsShown} (сообщение могло не дойти) · `} на телефоне ученика «ВНИМАНИЕ» на пару секунд`
                          : "Проснись! — на телефоне ученика «ВНИМАНИЕ» на пару секунд"
                      }
                      onClick={(ev) => {
                        ev.stopPropagation();
                        wake(e);
                      }}
                    >
                      <Icon name="bell" size={14} />
                      {/* Счётчик предупреждений: виден всегда, а не только при наведении на строку. */}
                      {e.warnings > 0 && (
                        <span className="num">
                          {e.warnings}
                          {e.warningsShown !== null && e.warningsShown < e.warnings && ` · показано ${e.warningsShown}`}
                        </span>
                      )}
                    </button>
                  )}
                  {e.participantId && (
                    <button
                      className="btn btn-icon roster-reset"
                      title="Сбросить: ученик выберет имя заново"
                      onClick={(ev) => {
                        ev.stopPropagation();
                        reset(e);
                      }}
                    >
                      <Icon name="x" size={14} />
                    </button>
                  )}
                </span>
                <span className="roster-activity">
                  <ActivityIndicator watch={e.progress?.watch} offline={e.presence === "offline" && !isDone(e)} />
                </span>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );

  return (
    <div className="page lesson-page">
      <div className="page-head">
        <div className="title-block">
          <div className="kicker">
            Урок · {lesson.mode === "named" ? "именной" : "открытый"} · начат в {started}
          </div>
          <h1 className="page-title">{lesson.className ?? "Открытый урок"}</h1>
        </div>
        <div className="page-actions">
          {statsWork && (
            <button
              className="btn btn-secondary btn-tall"
              aria-pressed={statsOpen}
              title="Сводка по вопросам работы: сколько решили каждый вопрос и какие варианты выбирали"
              onClick={() => setStatsOpen((v) => !v)}
            >
              <Icon name="list" size={14} /> По вопросам
            </button>
          )}
          <button className={running.length ? "btn btn-secondary btn-tall" : "btn btn-primary btn-tall"} onClick={() => setLaunchOpen(true)}>
            <Icon name="play" size={14} />{" "}
            {running.length ? "Ещё работу…" : works.length ? "Запустить следующую работу…" : "Запустить работу…"}
          </button>
          <button className="btn btn-secondary btn-tall danger" onClick={end}>
            Завершить урок
          </button>
        </div>
      </div>
      {errorBox}

      {!single &&
        works.map((w) => (
          <WorkBar
            key={w.id}
            work={w}
            entries={entries.filter((e) => e.workId === w.id)}
            several={works.length > 1}
            className={lesson.className}
            onChanged={onChanged}
            onError={onError}
            ask={ask}
          />
        ))}

      {statsWork ? (
        <div className={sideCol ? "lesson-cols even" : "lesson-cols wide"}>
          {students}
          {sideCol && (
            <div className="stats-col">
              {single && (
                <WorkBar
                  card
                  work={works[0]}
                  entries={entries.filter((e) => e.workId === works[0].id)}
                  several={false}
                  className={lesson.className}
                  onChanged={onChanged}
                  onError={onError}
                  ask={ask}
                />
              )}
              {/* Пока идут работы, подключаются по QR своей работы — на её панели. */}
              {running.length === 0 && <ConnectLine kicker={qrKicker} joinCode={lesson.joinCode} onNewCode={newCode} />}
              {statsOpen && (
                <>
                  <div className="section-head">
                    По вопросам
                    {works.length > 1 ? (
                      <select className="select stats-pick" value={statsWork.id} onChange={(e) => setStatsId(e.target.value)} title="Работа">
                        {works.map((w) => (
                          <option key={w.id} value={w.id}>
                            {w.title}
                          </option>
                        ))}
                      </select>
                    ) : (
                      <span className="aside">нажмите — варианты</span>
                    )}
                  </div>
                  {entries.some((e) => e.progress && e.workId === statsWork.id) ? (
                    <QuestionStats key={statsWork.id} workId={statsWork.id} version={String(rev)} />
                  ) : (
                    <p className="empty-note">Появится, когда ученики начнут отвечать.</p>
                  )}
                </>
              )}
            </div>
          )}
        </div>
      ) : (
        <div className="lesson-cols">
          <ConnectBlock kicker={qrKicker} joinCode={lesson.joinCode} onNewCode={newCode} />
          {students}
        </div>
      )}

      {detailOf && (
        <AttemptDetail
          workId={detailOf.workId}
          participantId={detailOf.participantId}
          offline={entries.some((e) => e.participantId === detailOf.participantId && e.presence === "offline")}
          onClose={() => setDetailOf(null)}
        />
      )}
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
    </div>
  );
}

/** Прогресс ученика по работе: полоска «1 / 3 · 67% верных» или «сдано · 3/4 б.» с оценкой. */
function Progress({ work, entry }: { work: Work; entry: RosterEntry }) {
  const p = entry.progress!;
  if (p.status === "in_progress") {
    return (
      <span className="progress warn-text">
        <span className="bar" style={{ width: 80 }}>
          <span style={{ width: `${(100 * p.answered) / Math.max(1, work.questionCount)}%` }} />
        </span>
        {/* Процент верных — по ответам, которые проверяются автоматически; развёрнутые ждут учителя. */}
        <span className="num" title="Отвечено вопросов и процент верных из данных на сейчас">
          {p.answered} / {work.questionCount}
          {p.checkable > 0 && ` · ${Math.round((100 * p.correct) / p.checkable)}% верных`}
        </span>
      </span>
    );
  }
  return (
    <span className={p.status === "submitted" ? "progress ok-text" : "progress warn-text"}>
      {p.variant && <span className="variant-chip">{p.variant.replace("Вариант ", "В")}</span>}
      {p.status === "submitted" ? "сдано" : "время вышло"} ·{" "}
      {p.pendingReview ? <i>{formatScore(p.score ?? 0)}/{formatScore(p.maxScore)} б. · не проверено</i> : <>{formatScore(p.score ?? 0)}/{formatScore(p.maxScore)} б.</>}
      {p.lateAnswers > 0 && <span className="warn-text" title="Откройте работу ученика, чтобы решить, засчитать ли">после конца: {p.lateAnswers}</span>}
      {p.grade !== null && (
        <span className={`grade g${p.grade}${p.pendingReview || p.lateAnswers > 0 ? " provisional" : ""}`}>
          {p.grade}
        </span>
      )}
    </span>
  );
}

/** Панель работы: название, таймер, сколько сдали, управление. card — вертикально, в колонке пульта. */
function WorkBar({
  work,
  entries,
  several,
  card = false,
  className,
  onChanged,
  onError,
  ask,
}: {
  work: Work;
  /** Ученики этой работы. */
  entries: RosterEntry[];
  /** На пульте несколько работ — подписать, кому эта. */
  several: boolean;
  /** Одна работа на пульте: панель в правой колонке — статистика и кнопки просторнее, чем в полосе. */
  card?: boolean;
  className: string | null;
  onChanged: () => void;
  onError: (e: string) => void;
  ask: ReturnType<typeof useDialog>[1];
}) {
  const running = work.endedAt === null;
  const startedN = entries.filter((e) => e.progress).length;
  const finished = entries.filter((e) => e.progress && e.progress.status !== "in_progress").length;
  const total = Math.max(startedN, entries.filter((e) => e.participantId).length);
  const canRelease = work.settings.results === "manual" && !work.resultsReleasedAt;
  const reviewWaits = givesReview(work) && !!work.settings.reviewAfterEnd;
  // QR работы: скан подключает сразу к ней (и показывает только её учеников).
  const { address, url, qr } = useConnection(running ? work.joinCode : "");
  const [zoomed, setZoomed] = useState(false);
  const [reviewing, setReviewing] = useState(false);
  const showQr = running && !!address;
  const pendingReview = entries.filter((e) => e.progress?.pendingReview).length;

  const newCode = async () => {
    const ok = await ask({
      title: `Новый QR-код для «${work.title}»?`,
      text: "Уже подключённые ученики продолжат работу. Старый QR этой работы — например, сфотографированный — перестанет пускать.",
      buttons: [
        { id: "cancel", label: "Отмена" },
        { id: "new", label: "Новый QR", kind: "primary" },
      ],
    });
    if (ok !== "new") return;
    try {
      await workNewCode(work.id);
      onChanged();
    } catch (e) {
      onError(String(e));
    }
  };

  const end = async () => {
    const left = startedN - finished;
    const ok = await ask({
      title: "Завершить работу?",
      text:
        (left > 0
          ? `«${work.title}»: ещё не сдали ${left}. Им засчитаются ответы, которые они успели дать.`
          : `«${work.title}» закроется для всех, кому выдана.`) +
        (reviewWaits && !canRelease ? " Ученикам откроется разбор с верными ответами." : ""),
      buttons: [
        { id: "cancel", label: "Отмена" },
        { id: "end", label: "Завершить", kind: "danger" },
      ],
    });
    if (ok !== "end") return;
    try {
      await workEnd(work.id);
      onChanged();
    } catch (e) {
      onError(String(e));
    }
  };

  const release = async () => {
    const left = startedN - finished;
    if (left > 0) {
      const ok = await ask({
        title: "Открыть результаты сейчас?",
        text: `Ещё не сдали: ${left}. Сдавшие сразу увидят результат — остальные увидят свой, когда сдадут.${reviewWaits ? " Верные ответы — после конца работы." : ""}`,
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
      await workExtend(work.id, min);
      onChanged();
    } catch (e) {
      onError(String(e));
    }
  };

  return (
    <div className={`workbar${running ? " running" : ""}${several ? " compact" : ""}${showQr ? " with-qr" : ""}${card ? " card" : ""}`}>
      {showQr && (
        <button
          className="qr-frame small"
          title="Показать QR этой работы на весь экран"
          onClick={() => setZoomed(true)}
          dangerouslySetInnerHTML={{ __html: qr }}
        />
      )}
      {reviewing && (
        <ReviewDialog
          workId={work.id}
          title={work.title}
          onClose={() => {
            setReviewing(false);
            onChanged();
          }}
        />
      )}
      {zoomed && (
        <QrOverlay
          svg={qr}
          url={url}
          kicker={`${work.title}${className ? ` · ${className}` : ""}`}
          onClose={() => setZoomed(false)}
        />
      )}
      <div className="workbar-title">
        <div className="kicker">
          <span className={running ? "sdot accent" : "sdot"} /> {running ? "Идёт работа" : "Работа завершена"}
          {work.assignees
            ? work.assignees.length
              ? ` · для ${count(work.assignees.length, STUDENTS_GEN)}`
              : " · по QR-коду"
            : several
              ? " · для остальных"
              : ""}
        </div>
        <span className="workbar-name">{work.title}</span>
        {showQr && (
          <span className="workbar-link">
            <span className="num">{url.replace("http://", "")}</span> ·{" "}
            <button className="link" onClick={() => setZoomed(true)}>
              на весь экран
            </button>{" "}
            ·{" "}
            <button className="link" onClick={newCode}>
              новый QR
            </button>
          </span>
        )}
      </div>
      <div className="workbar-stats">
        {running && work.deadlineAt !== null ? <Countdown deadlineAt={work.deadlineAt} /> : <span />}
        <div className="workbar-stat">
          <span className="big-num num">
            {finished}
            <span className="of"> / {total}</span>
          </span>
          <span className="label">сдали</span>
        </div>
      </div>
      <div className="workbar-actions">
        {pendingReview > 0 && (
          <button className="btn btn-primary" onClick={() => setReviewing(true)} title="Оценить развёрнутые ответы">
            Проверить · {pendingReview}
          </button>
        )}
        {work.settings.results === "manual" &&
          (canRelease ? (
            <button className="btn btn-primary" onClick={release} disabled={finished === 0} title="Сдавшие увидят свой результат">
              Открыть результаты
            </button>
          ) : (
            <span className="hint">результаты открыты ученикам</span>
          ))}
        {running && reviewWaits && <span className="hint">разбор ученикам — после конца работы</span>}
        {running && (
          <div className="workbar-row">
            {work.deadlineAt !== null && (
              <>
                <button className="btn btn-secondary" onClick={() => extend(-1)} title="Убавить всем минуту">
                  −1 мин
                </button>
                <button className="btn btn-secondary" onClick={() => extend(5)} title="Добавить всем 5 минут">
                  +5 мин
                </button>
              </>
            )}
            <button className="btn btn-secondary danger" onClick={end}>
              Завершить
            </button>
          </div>
        )}
      </div>
    </div>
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
  return (
    <div className="workbar-stat">
      <span className={left <= 60 ? "big-num num warn-text" : "big-num num"}>{left === 0 ? "0:00" : text}</span>
      <span className="label">{left === 0 ? "время вышло" : "осталось"}</span>
    </div>
  );
}
