import { useEffect, useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  DEFAULT_GRADE_SCALE,
  DEFAULT_WORK_SETTINGS,
  type LessonMode,
  type LessonView,
  type ResultsPolicy,
  type SchoolClass,
  type TestDoc,
  type WorkSettings,
} from "@testor/shared";
import { classesList, lessonEnd, lessonView, testOpen, testsDir, workStart } from "../api";
import { questionIssues, totalPoints } from "../model";
import { count, POINTS, QUESTIONS, STUDENTS } from "../text";
import { Check, Radio } from "./Controls";
import { Icon } from "./Icon";
import { TestPicker } from "./TestPicker";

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

const RESULTS: [ResultsPolicy, string, string][] = [
  ["immediate", "Сразу после сдачи", "балл, оценка и разбор: где верно, где нет"],
  ["manual", "Когда я открою", "кнопкой на пульте — например, когда сдадут все"],
  ["never", "Не показывать", "ученик увидит только «работа сдана»"],
];

interface Props {
  /** Тест уже выбран («Раздать» из редактора или библиотеки) — сразу шаг параметров. */
  doc?: TestDoc;
  path?: string | null;
  onLaunched: () => void;
  onClose: () => void;
}

/**
 * Мастер запуска работы: 1 — тест, 2 — параметры. Если урок не идёт — заодно начинает урок
 * (вход «Раздать»); если идёт — предлагает запустить в нём или начать новый.
 */
export function LaunchWork({ doc: givenDoc, path: givenPath, onLaunched, onClose }: Props) {
  const [step, setStep] = useState<"test" | "params">(givenDoc ? "params" : "test");
  const [doc, setDoc] = useState<TestDoc | null>(givenDoc ?? null);
  const [path, setPath] = useState<string | null>(givenPath ?? null);
  const [selected, setSelected] = useState<string | null>(givenPath ?? null);
  const [lesson, setLesson] = useState<LessonView | null | undefined>(undefined);
  const [classes, setClasses] = useState<SchoolClass[]>([]);
  const [settings, setSettings] = useState<WorkSettings>(loadSettings);
  const [timerOn, setTimerOn] = useState(settings.timerMinutes !== null);
  const [minutes, setMinutes] = useState(settings.timerMinutes ?? 20);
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
  }, []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const openTest = async (p: string) => {
    try {
      setDoc(await testOpen(p));
      setPath(p);
      setSelected(p);
      setError(null);
      setStep("params");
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
    if (typeof p === "string") openTest(p);
  };

  const problems = doc ? doc.questions.map((q, i) => [i + 1, questionIssues(q)] as const).filter(([, x]) => x.length) : [];
  const newLessonNeeded = lesson === null || !useCurrent;
  const workRunning = !!lesson?.work && lesson.work.endedAt === null;
  const g = settings.gradeScale;
  const scaleValid = g.three >= 0 && g.three < g.four && g.four < g.five && g.five <= 100;

  const launch = async () => {
    if (!doc) return;
    const finalSettings: WorkSettings = { ...settings, timerMinutes: timerOn ? Math.max(1, Math.round(minutes)) : null };
    setBusy(true);
    setError(null);
    try {
      if (lesson && !useCurrent) await lessonEnd();
      await workStart(doc, path, finalSettings, newLessonNeeded ? { mode, classId: mode === "named" ? classId : null } : null);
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

  const canLaunch =
    scaleValid &&
    !!doc &&
    problems.length === 0 &&
    !busy &&
    !(!newLessonNeeded && workRunning) &&
    !(newLessonNeeded && mode === "named" && !classId);

  const steps = (
    <span className="steps">
      <span className={step === "test" ? "on" : ""}>1 Тест</span> — <span className={step === "params" ? "on" : ""}>2 Параметры</span>
    </span>
  );

  return (
    <div className="backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className={step === "test" ? "sheet launch narrow" : "sheet launch"} role="dialog" aria-label="Запуск работы">
        <div className="sheet-head">
          <h2>{givenDoc ? "Раздать тест" : "Запустить работу"}</h2>
          {!givenDoc && steps}
        </div>

        {step === "test" ? (
          <TestPicker selected={selected} onSelect={setSelected} onOpenFile={pickFile} />
        ) : (
          doc && (
            <>
              <div className="launch-test">
                <span className="launch-title">{doc.title.trim() || "Без названия"}</span>
                <span className="muted">
                  {count(doc.questions.length, QUESTIONS)} · {count(totalPoints(doc), POINTS)}
                </span>
                {!givenDoc && (
                  <button className="btn btn-ghost" style={{ marginLeft: "auto" }} onClick={() => setStep("test")}>
                    Другой тест
                  </button>
                )}
              </div>

              {problems.length > 0 && (
                <div className="alert warn">
                  <Icon name="alert" size={14} />
                  <div>
                    Тест нельзя запустить — исправьте в конструкторе:
                    <ul>
                      {problems.slice(0, 5).map(([n, issues]) => (
                        <li key={n}>
                          Вопрос {n}: {issues.join(", ").toLowerCase()}
                        </li>
                      ))}
                    </ul>
                  </div>
                </div>
              )}

              <div className="launch-cols">
                <div className="launch-col">
                  <div className="launch-group">
                    <div className="kicker">Урок</div>
                    {lesson && (
                      <>
                        <Radio checked={useCurrent} onChange={() => setUseCurrent(true)}>
                          В текущем уроке{lesson.lesson.className ? ` · ${lesson.lesson.className}` : ""}, подключено{" "}
                          {lesson.entries.filter((e) => e.participantId).length}
                          {workRunning && (
                            <span className="hint" style={{ display: "block" }}>
                              Сейчас идёт работа «{lesson.work!.title}» — сначала завершите её.
                            </span>
                          )}
                        </Radio>
                        <Radio checked={!useCurrent} onChange={() => setUseCurrent(false)}>
                          Завершить текущий урок и начать новый
                        </Radio>
                      </>
                    )}
                    {newLessonNeeded && (
                      <div className={lesson ? "launch-sub" : ""}>
                        <Radio checked={mode === "open"} onChange={() => setMode("open")}>
                          <b>Открытый</b> <span className="hint">— ученик сам вводит фамилию и имя</span>
                        </Radio>
                        <Radio
                          checked={mode === "named"}
                          disabled={!classes.some((c) => c.studentCount > 0)}
                          onChange={() => setMode("named")}
                        >
                          <b>Именной</b> <span className="hint">— выбор себя из списка класса</span>
                        </Radio>
                        {mode === "named" && (
                          <select className="select" style={{ marginLeft: 26 }} value={classId} onChange={(e) => setClassId(e.target.value)}>
                            {classes.map((c) => (
                              <option key={c.id} value={c.id} disabled={c.studentCount === 0}>
                                {c.name} · {count(c.studentCount, STUDENTS)}
                              </option>
                            ))}
                          </select>
                        )}
                      </div>
                    )}
                  </div>

                  <div className="launch-group">
                    <div className="kicker">Параметры</div>
                    <div className="timer-row">
                      <Check inline checked={timerOn} onChange={setTimerOn}>
                        Ограничить время
                      </Check>
                      <input
                        className="input short num"
                        type="number"
                        min={1}
                        max={300}
                        value={minutes}
                        disabled={!timerOn}
                        onChange={(e) => setMinutes(e.target.valueAsNumber || 1)}
                        aria-label="Минут"
                      />
                      мин
                    </div>
                    {timerOn && <div className="hint indent">Когда время выйдет, работа закроется сама — засчитаются данные ответы.</div>}
                    <Check checked={settings.shuffleQuestions} onChange={(v) => setSettings({ ...settings, shuffleQuestions: v })}>
                      Перемешать вопросы
                    </Check>
                    <Check checked={settings.shuffleOptions} onChange={(v) => setSettings({ ...settings, shuffleOptions: v })}>
                      Перемешать варианты ответов
                    </Check>
                    <div className="hint indent">У каждого ученика свой порядок — соседям сложнее списать.</div>
                    <Check checked={settings.lockAnswers} onChange={(v) => setSettings({ ...settings, lockAnswers: v })}>
                      Запретить менять ответ
                    </Check>
                    <div className="hint indent">Ученик выбирает и нажимает «Ответить» — после этого ответ не изменить.</div>
                  </div>
                </div>

                <div className="launch-col">
                  <div className="launch-group">
                    <div className="kicker">Результаты для учеников</div>
                    {RESULTS.map(([value, label, hint]) => (
                      <Radio key={value} checked={settings.results === value} onChange={() => setSettings({ ...settings, results: value })}>
                        <b>{label}</b>
                        <br />
                        <span className="hint">{hint}</span>
                      </Radio>
                    ))}
                    {settings.results !== "never" && (
                      <>
                        <Check checked={settings.showCorrect} onChange={(v) => setSettings({ ...settings, showCorrect: v })}>
                          Показывать в разборе правильные ответы
                        </Check>
                        <Check checked={settings.allowDownload} onChange={(v) => setSettings({ ...settings, allowDownload: v })}>
                          Разрешить сохранить разбор картинкой
                        </Check>
                      </>
                    )}
                  </div>

                  <div className="launch-group">
                    <div className="group-head">
                      <span className="kicker">Оценки · % от максимума</span>
                      <button className="link" onClick={() => setSettings({ ...settings, gradeScale: DEFAULT_GRADE_SCALE })} title="50 / 70 / 85">
                        по умолчанию
                      </button>
                    </div>
                    <div className="thresholds">
                      {(["three", "four", "five"] as const).map((k, i) => (
                        <label key={k}>
                          <span className={`grade g${i + 3}`}>{i + 3}</span>от
                          <input
                            className="input short num"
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
                    </div>
                    {!scaleValid && <div className="hint warn-text">Пороги должны расти: «3» &lt; «4» &lt; «5», от 0 до 100.</div>}
                  </div>
                </div>
              </div>
            </>
          )
        )}

        {error && (
          <div className="alert" onClick={() => setError(null)}>
            {error}
          </div>
        )}

        <div className="sheet-foot">
          <button className="btn btn-secondary btn-tall" onClick={onClose}>
            Отмена
          </button>
          {step === "test" ? (
            <button className="btn btn-primary btn-tall" disabled={!selected} onClick={() => selected && openTest(selected)}>
              Далее <Icon name="arrow" />
            </button>
          ) : (
            <button className="btn btn-primary btn-tall" disabled={!canLaunch} onClick={launch}>
              <Icon name="play" size={14} /> {busy ? "Запускаю…" : newLessonNeeded ? "Начать урок и раздать" : "Запустить"}
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
