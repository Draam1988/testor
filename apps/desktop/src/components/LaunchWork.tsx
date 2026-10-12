import { useEffect, useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  DEFAULT_GRADE_SCALE,
  DEFAULT_WORK_SETTINGS,
  type ResultsPolicy,
  type LessonMode,
  type LessonView,
  type RecentTest,
  type SchoolClass,
  type TestDoc,
  type WorkSettings,
} from "@testor/shared";
import { classesList, lessonEnd, lessonView, recentList, testOpen, testsDir, workStart } from "../api";
import { questionIssues, totalPoints } from "../model";

const SETTINGS_KEY = "testor.lastWorkSettings";

/** Параметры прошлого запуска — как значения по умолчанию для следующего. */
function loadSettings(): WorkSettings {
  try {
    const saved = JSON.parse(localStorage.getItem(SETTINGS_KEY) ?? "{}");
    return { ...DEFAULT_WORK_SETTINGS, ...saved, gradeScale: { ...DEFAULT_GRADE_SCALE, ...saved.gradeScale } };
  } catch {
    return DEFAULT_WORK_SETTINGS;
  }
}

interface Props {
  /** Тест уже выбран («Раздать» из редактора или списка). Иначе — выбор теста в окне. */
  doc?: TestDoc;
  path?: string | null;
  onLaunched: () => void;
  onClose: () => void;
}

/**
 * Окно запуска работы. Если урок не идёт — заодно начинает урок (вход «Раздать»).
 * Если идёт — предлагает запустить в нём или начать новый.
 */
export function LaunchWork({ doc: givenDoc, path: givenPath, onLaunched, onClose }: Props) {
  const [doc, setDoc] = useState<TestDoc | null>(givenDoc ?? null);
  const [path, setPath] = useState<string | null>(givenPath ?? null);
  const [recent, setRecent] = useState<RecentTest[]>([]);
  const [lesson, setLesson] = useState<LessonView | null | undefined>(undefined);
  const [classes, setClasses] = useState<SchoolClass[]>([]);
  const [settings, setSettings] = useState<WorkSettings>(loadSettings);
  const [timerOn, setTimerOn] = useState(settings.timerMinutes !== null);
  const [minutes, setMinutes] = useState(settings.timerMinutes ?? 20);
  // Урок: продолжить текущий или начать новый.
  const [useCurrent, setUseCurrent] = useState(true);
  const [mode, setMode] = useState<LessonMode>("open");
  const [classId, setClassId] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    lessonView().then(setLesson).catch((e) => setError(String(e)));
    classesList()
      .then((list) => {
        setClasses(list);
        setClassId(list.find((c) => c.studentCount > 0)?.id ?? "");
      })
      .catch(() => {});
    if (!givenDoc) recentList().then((r) => setRecent(r.filter((x) => x.exists))).catch(() => {});
  }, []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const pick = async (p: string) => {
    try {
      setDoc(await testOpen(p));
      setPath(p);
      setError(null);
    } catch (e) {
      setError(`Не удалось открыть тест: ${e}`);
    }
  };

  const pickFile = async () => {
    const p = await openDialog({
      title: "Выберите тест",
      defaultPath: await testsDir(),
      filters: [{ name: "Тест", extensions: ["test"] }],
    });
    if (typeof p === "string") pick(p);
  };

  const problems = doc ? doc.questions.map((q, i) => [i + 1, questionIssues(q)] as const).filter(([, x]) => x.length) : [];
  const newLessonNeeded = lesson === null || !useCurrent;
  const workRunning = !!lesson?.work && lesson.work.endedAt === null;

  const launch = async () => {
    if (!doc) return;
    const finalSettings: WorkSettings = { ...settings, timerMinutes: timerOn ? Math.max(1, Math.round(minutes)) : null };
    setBusy(true);
    setError(null);
    try {
      if (lesson && !useCurrent) await lessonEnd();
      await workStart(
        doc,
        path,
        finalSettings,
        newLessonNeeded ? { mode, classId: mode === "named" ? classId : null } : null,
      );
      try {
        localStorage.setItem(SETTINGS_KEY, JSON.stringify(finalSettings));
      } catch {
        /* не страшно */
      }
      onLaunched();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  if (lesson === undefined) return null;

  const g = settings.gradeScale;
  const scaleValid = g.three >= 0 && g.three < g.four && g.four < g.five && g.five <= 100;
  const canLaunch =
    scaleValid &&
    !!doc && problems.length === 0 && !busy && !(useCurrent && workRunning) && !(newLessonNeeded && mode === "named" && !classId);

  return (
    <div className="modal-backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="modal launch" role="dialog" aria-label="Запуск работы">
        <h3>{givenDoc ? "Раздать тест" : "Запустить работу"}</h3>

        {/* Тест */}
        {doc ? (
          <div className="launch-test">
            <div>
              <b>{doc.title.trim() || "Без названия"}</b>
              <div className="muted small">
                вопросов: {doc.questions.length} · баллов: {totalPoints(doc)}
              </div>
            </div>
            {!givenDoc && (
              <button className="ghost" onClick={() => setDoc(null)}>
                Другой тест
              </button>
            )}
          </div>
        ) : (
          <div className="launch-pick">
            <div className="muted small">Выберите тест:</div>
            <ul>
              {recent.map((r) => (
                <li key={r.path}>
                  <button onClick={() => pick(r.path)}>{r.title.trim() || r.path.split(/[\\/]/).pop()}</button>
                </li>
              ))}
            </ul>
            <button className="ghost" onClick={pickFile}>
              Открыть файл…
            </button>
          </div>
        )}

        {problems.length > 0 && (
          <div className="alert">
            Тест нельзя запустить — исправьте в конструкторе:
            <ul>
              {problems.slice(0, 5).map(([n, issues]) => (
                <li key={n}>
                  Вопрос {n}: {issues.join(", ").toLowerCase()}
                </li>
              ))}
            </ul>
          </div>
        )}

        {/* Урок */}
        <fieldset className="launch-section">
          <legend>Урок</legend>
          {lesson && (
            <>
              <label className="radio-row">
                <input type="radio" checked={useCurrent} onChange={() => setUseCurrent(true)} />
                <span>
                  В текущем уроке{lesson.lesson.className ? ` (${lesson.lesson.className})` : ""} — подключено:{" "}
                  {lesson.entries.filter((e) => e.participantId).length}
                  {workRunning && <span className="warn-inline"> · сейчас идёт работа «{lesson.work!.title}», сначала завершите её</span>}
                </span>
              </label>
              <label className="radio-row">
                <input type="radio" checked={!useCurrent} onChange={() => setUseCurrent(false)} />
                <span>Завершить текущий урок и начать новый</span>
              </label>
            </>
          )}
          {newLessonNeeded && (
            <div className="launch-lesson">
              <label className="radio-row">
                <input type="radio" checked={mode === "open"} onChange={() => setMode("open")} />
                <span>
                  <b>Открытый</b> <span className="muted">— ученик сам вводит фамилию и имя</span>
                </span>
              </label>
              <label className="radio-row">
                <input
                  type="radio"
                  checked={mode === "named"}
                  disabled={!classes.some((c) => c.studentCount > 0)}
                  onChange={() => setMode("named")}
                />
                <span>
                  <b>Именной</b> <span className="muted">— выбор себя из списка класса</span>
                </span>
              </label>
              {mode === "named" && (
                <select value={classId} onChange={(e) => setClassId(e.target.value)}>
                  {classes.map((c) => (
                    <option key={c.id} value={c.id} disabled={c.studentCount === 0}>
                      {c.name} ({c.studentCount})
                    </option>
                  ))}
                </select>
              )}
            </div>
          )}
        </fieldset>

        {/* Параметры */}
        <fieldset className="launch-section">
          <legend>Параметры</legend>
          <label className="check-row">
            <input type="checkbox" checked={timerOn} onChange={(e) => setTimerOn(e.target.checked)} />
            <span>Ограничить время:</span>
            <input
              type="number"
              min={1}
              max={300}
              value={minutes}
              disabled={!timerOn}
              onChange={(e) => setMinutes(e.target.valueAsNumber || 1)}
              className="minutes"
            />
            <span>мин</span>
          </label>
          {timerOn && <p className="muted small timer-note">Когда время выйдет, работа закроется сама — засчитаются данные ответы.</p>}
          <label className="check-row">
            <input
              type="checkbox"
              checked={settings.shuffleQuestions}
              onChange={(e) => setSettings({ ...settings, shuffleQuestions: e.target.checked })}
            />
            <span>Перемешать вопросы</span>
          </label>
          <label className="check-row">
            <input
              type="checkbox"
              checked={settings.shuffleOptions}
              onChange={(e) => setSettings({ ...settings, shuffleOptions: e.target.checked })}
            />
            <span>Перемешать варианты ответов</span>
          </label>
          <p className="muted small">У каждого ученика будет свой порядок — соседям сложнее списать.</p>
        </fieldset>

        <fieldset className="launch-section">
          <legend>Результаты для учеников</legend>
          {(
            [
              ["immediate", "Сразу после сдачи", "балл, оценка и разбор: где верно, где нет"],
              ["manual", "Когда я открою", "кнопка на пульте — например, после того как сдадут все"],
              ["never", "Не показывать", "ученик увидит только «работа сдана»"],
            ] as [ResultsPolicy, string, string][]
          ).map(([value, label, hint]) => (
            <label key={value} className="radio-row">
              <input type="radio" checked={settings.results === value} onChange={() => setSettings({ ...settings, results: value })} />
              <span>
                <b>{label}</b> <span className="muted">— {hint}</span>
              </span>
            </label>
          ))}
          {settings.results !== "never" && (
            <label className="check-row">
              <input
                type="checkbox"
                checked={settings.showCorrect}
                onChange={(e) => setSettings({ ...settings, showCorrect: e.target.checked })}
              />
              <span>Показывать в разборе правильные ответы</span>
            </label>
          )}
          <div className="grade-scale">
            <span>Оценки, % от максимума:</span>
            {(["three", "four", "five"] as const).map((k, i) => (
              <label key={k}>
                «{i + 3}» от
                <input
                  type="number"
                  min={0}
                  max={100}
                  value={settings.gradeScale[k]}
                  onChange={(e) =>
                    setSettings({ ...settings, gradeScale: { ...settings.gradeScale, [k]: e.target.valueAsNumber || 0 } })
                  }
                />
              </label>
            ))}
            <button
              className="linklike"
              onClick={() => setSettings({ ...settings, gradeScale: DEFAULT_GRADE_SCALE })}
              title="50 / 70 / 85"
            >
              по умолчанию
            </button>
          </div>
          {!scaleValid && <p className="warn-inline small">Пороги должны расти: «3» &lt; «4» &lt; «5», от 0 до 100.</p>}
        </fieldset>

        {error && <div className="alert">{error}</div>}

        <div className="modal-actions">
          <button onClick={onClose}>Отмена</button>
          <button className="primary" disabled={!canLaunch} onClick={launch}>
            {busy ? "Запускаю…" : newLessonNeeded ? "Начать урок и раздать" : "Запустить"}
          </button>
        </div>
      </div>
    </div>
  );
}
