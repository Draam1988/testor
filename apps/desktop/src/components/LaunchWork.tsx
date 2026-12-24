import { useEffect, useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  DEFAULT_GRADE_SCALE,
  DEFAULT_WORK_SETTINGS,
  type LessonMode,
  type LessonView,
  type ResultsPolicy,
  type RoomCode,
  type RosterEntry,
  type SchoolClass,
  type TestDoc,
  type VariantMode,
  type WorkSettings,
} from "@testor/shared";
import { classesList, lessonView, roomCodesList, testOpen, testsDir, workStart } from "../api";
import { awaitsRelease, givesResult, hasVariants, questionIssues, variantQuestions } from "../model";
import { loadProbeSite, probeUrlOf, saveProbeSite } from "../probeSite";
import { count, POINTS, QUESTIONS, STUDENTS } from "../text";
import { Check, Radio } from "./Controls";
import { Icon } from "./Icon";
import { useDialog } from "./Dialog";
import { LoadError } from "./LoadError";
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
  ["immediate", "Когда работа закончится", "сами: балл, оценка и счёт верных ответов"],
  ["manual", "Когда я открою", "кнопкой на пульте после конца работы"],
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
  const [probeOn, setProbeOn] = useState(!!settings.probeUrl);
  const [probeSite, setProbeSite] = useState(loadProbeSite);
  const probeUrl = probeUrlOf(probeSite);
  const [useCurrent, setUseCurrent] = useState(true);
  const [mode, setMode] = useState<LessonMode>("open");
  const [classId, setClassId] = useState("");
  const [codes, setCodes] = useState<RoomCode[]>([]);
  const [roomCodeId, setRoomCodeId] = useState("");
  // Кому выдать в текущем уроке: всем (остальным) или отмеченным ученикам.
  const [toAll, setToAll] = useState(true);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [error, setError] = useState<string | null>(null);
  const [dialog, ask] = useDialog();
  const [busy, setBusy] = useState(false);

  const [loadError, setLoadError] = useState<string | null>(null);
  const load = () => {
    setLoadError(null);
    Promise.all([lessonView(), classesList(), roomCodesList()])
      .then(([lesson, list, codes]) => {
        setClasses(list);
        setClassId(list.find((c) => c.studentCount > 0)?.id ?? "");
        setCodes(codes);
        setLesson(lesson);
      })
      .catch((e) => setLoadError(String(e)));
  };
  useEffect(load, []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && !dialog && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose, dialog]);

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

  const problems = doc
    ? hasVariants(doc)
        ? doc.variants.flatMap((v) =>
            variantQuestions(doc, v.id)
              .map((q, i) => [`${v.name}, ${i + 1}`, questionIssues(q)] as const)
              .filter(([, x]) => x.length),
          )
        : doc.questions.map((q, i) => [String(i + 1), questionIssues(q)] as const).filter(([, x]) => x.length)
    : [];
  const newLessonNeeded = lesson === null || !useCurrent;
  const running = lesson?.works.filter((w) => w.endedAt === null) ?? [];
  // Работа «для всех» уже идёт — новую можно выдать только отмеченным.
  const allRunning = running.find((w) => w.assignees === null);
  const forAll = toAll && !allRunning;
  /** Чем занят ученик: работа, выданная ему явно, или начатая работа «для всех». */
  const busyWith = (e: RosterEntry) => {
    const w = running.find((w) => w.id === e.workId);
    return w && (w.assignees !== null || e.progress) ? w : undefined;
  };
  const pickable = (lesson?.entries ?? []).filter((e) => !busyWith(e));
  const keyOf = (e: RosterEntry) => e.studentId ?? e.participantId ?? "";
  const assignees = newLessonNeeded || forAll ? null : pickable.map(keyOf).filter((k) => picked.has(k));
  const g = settings.gradeScale;
  const scaleValid = g.three >= 0 && g.three < g.four && g.four < g.five && g.five <= 100;

  const launch = async () => {
    if (!doc || dialog) return;
    if (lesson && newLessonNeeded && running.length) {
      // Пока окно было открыто, ученики могли начать писать.
      const now = await lessonView().catch(() => null);
      const writing = (now ?? lesson).entries.filter((e) => e.progress?.status === "in_progress" && running.some((w) => w.id === e.workId)).length;
      const ok = await ask({
        title: "Завершить урок и начать новый?",
        text:
          `${running.length > 1 ? "Закроются работы" : "Закроется работа"} ${running.map((w) => `«${w.title}»`).join(", ")}. ` +
          (writing ? `Ещё пишут: ${writing}. Им засчитаются ответы, которые успели дойти до программы. ` : "") +
          (running.some(givesResult) ? "Свои результаты ученики уже не увидят. " : "") +
          "Для нового урока нужно будет снова отсканировать QR-код.",
        buttons: [
          { id: "cancel", label: "Отмена" },
          { id: "end", label: "Завершить и начать", kind: "danger" },
        ],
      });
      if (ok !== "end") return;
    }
    const finalSettings: WorkSettings = { ...settings, timerMinutes: timerOn ? Math.max(1, Math.round(minutes)) : null, probeUrl: probeOn ? probeUrl : null };
    setBusy(true);
    setError(null);
    try {
      await workStart(
        doc,
        path,
        finalSettings,
        assignees,
        newLessonNeeded ? { mode, classId: mode === "named" ? classId : null, roomCodeId: roomCodeId || null, insteadOf: lesson?.lesson.id ?? null } : null,
      );
      try {
        if (probeOn) saveProbeSite(probeSite);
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

  if (lesson === undefined)
    return loadError && (
      <div className="backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
        <div className="dialog" role="dialog" aria-label="Запуск работы">
          <LoadError error={loadError} onRetry={load} />
          <div className="dialog-actions">
            <button className="btn btn-secondary" onClick={onClose}>
              Закрыть
            </button>
          </div>
        </div>
      </div>
    );

  const canLaunch =
    scaleValid &&
    (!probeOn || probeUrl !== null) &&
    !!doc &&
    problems.length === 0 &&
    !busy &&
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
                  {count(variantQuestions(doc, null).length, QUESTIONS)} · {count(variantQuestions(doc, null).reduce((n, q) => n + q.points, 0), POINTS)}{hasVariants(doc) && ` · вариантов: ${doc.variants.length}`}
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
                          {n.includes(",") ? n.replace(", ", ", вопрос ") : `Вопрос ${n}`}: {issues.join(", ").toLowerCase()}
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
                          {running.length > 0 && (
                            <span className="hint" style={{ display: "block" }}>
                              Уже идёт: {running.map((w) => `«${w.title}»`).join(", ")}
                            </span>
                          )}
                        </Radio>
                        <Radio checked={!useCurrent} onChange={() => setUseCurrent(false)}>
                          Завершить текущий урок и начать новый
                        </Radio>
                        {lesson?.works.some(givesResult) && (
                          <div className="hint indent warn-text">
                            {useCurrent
                              ? "У тех, кто получит новую работу, закроются результаты прежней."
                              : "Результаты прежней работы на телефонах закроются."}
                            {running.length === 0 && lesson.works.some(awaitsRelease) &&
                              ` Вы их ещё не открыли (${lesson.works.filter(awaitsRelease).map((w) => `«${w.title}»`).join(", ")}): после запуска новой работы это будет уже нельзя.`}
                          </div>
                        )}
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
                        {codes.length > 0 && (
                          <select
                            className="select"
                            style={{ marginLeft: 26, marginTop: 8 }}
                            value={roomCodeId}
                            onChange={(e) => setRoomCodeId(e.target.value)}
                            title="Постоянный код кабинета — напечатанный QR-плакат"
                          >
                            <option value="">Случайный код урока</option>
                            {codes.map((rc) => (
                              <option key={rc.id} value={rc.id}>
                                {rc.label} · {rc.code} — плакат в кабинете
                              </option>
                            ))}
                          </select>
                        )}
                      </div>
                    )}
                  </div>

                  {!newLessonNeeded && lesson && (
                    <div className="launch-group">
                      <div className="kicker">Кому</div>
                      <Radio checked={forAll} disabled={!!allRunning} onChange={() => setToAll(true)}>
                        {running.length ? "Всем остальным" : "Всем"}
                        <span className="hint" style={{ display: "block" }}>
                          {allRunning
                            ? `Для всех уже идёт «${allRunning.title}»`
                            : running.length
                              ? "Кому не выдана идущая работа — и тем, кто подключится позже"
                              : "И тем, кто подключится позже"}
                        </span>
                      </Radio>
                      <Radio checked={!forAll} onChange={() => setToAll(false)}>
                        Отмеченным или по QR-коду <span className="hint">— например, второй вариант</span>
                      </Radio>
                      {!forAll &&
                        (lesson.entries.length === 0 ? (
                          <p className="hint launch-sub">Пока никто не подключился — ученики подключатся по QR-коду работы.</p>
                        ) : (
                          <div className="pick-list launch-sub">
                            {lesson.entries.map((e) => {
                              const busy = busyWith(e);
                              const k = keyOf(e);
                              return (
                                <Check
                                  key={k}
                                  disabled={!!busy}
                                  checked={!busy && picked.has(k)}
                                  onChange={(v) => {
                                    const next = new Set(picked);
                                    if (v) next.add(k);
                                    else next.delete(k);
                                    setPicked(next);
                                  }}
                                >
                                  {e.name}
                                  {busy ? (
                                    <span className="hint"> · пишет «{busy.title}»</span>
                                  ) : (
                                    e.presence === "absent" && <span className="hint"> · не подключился</span>
                                  )}
                                </Check>
                              );
                            })}
                          </div>
                        ))}
                      {!forAll && (
                        <div className="hint" style={{ marginLeft: 26 }}>
                          {assignees?.length
                            ? lesson.lesson.mode === "named"
                              ? `Отмечено: ${assignees.length} — по QR этой работы смогут подключиться только они.`
                              : `Отмечено: ${assignees.length}. По QR этой работы подключатся и новые ученики.`
                            : "Никого не отмечено — работу получат те, кто отсканирует её QR-код."}
                          {pickable.length > 0 && (
                            <>
                              {" · "}
                              <button className="link" onClick={() => setPicked(new Set(pickable.map(keyOf)))}>
                                отметить всех свободных
                              </button>
                              {" · "}
                              <button className="link" onClick={() => setPicked(new Set())}>
                                снять
                              </button>
                            </>
                          )}
                        </div>
                      )}
                    </div>
                  )}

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
                    {timerOn && <div className="hint indent">Когда время выйдет, работа закроется сама — засчитаются ответы, которые успели дойти.</div>}
                    {doc && hasVariants(doc) && (
                      <>
                        <Check
                          checked={settings.variantMode !== "off"}
                          onChange={(v) => setSettings({ ...settings, variantMode: v ? "circle" : "off" })}
                        >
                          Разные варианты ({doc.variants.length})
                        </Check>
                        {settings.variantMode !== "off" ? (
                          <div className="indent">
                            <div className="seg" role="radiogroup" aria-label="Как раздавать варианты">
                              {(
                                [
                                  ["circle", "По кругу"],
                                  ["random", "Случайно"],
                                ] as [VariantMode, string][]
                              ).map(([id, label]) => (
                                <button
                                  key={id}
                                  role="radio"
                                  aria-checked={settings.variantMode === id}
                                  className={settings.variantMode === id ? "on" : ""}
                                  onClick={() => setSettings({ ...settings, variantMode: id })}
                                >
                                  {label}
                                </button>
                              ))}
                            </div>
                            <div className="hint">
                              {settings.variantMode === "circle"
                                ? "Варианты выдаются по порядку входа: 1, 2, 1, 2… — соседи почти всегда получают разное."
                                : "Каждый ученик получает случайный вариант."}
                            </div>
                          </div>
                        ) : (
                          <div className="hint indent">Без галочки все получат «{doc.variants[0].name}».</div>
                        )}
                      </>
                    )}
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
                    <Check checked={!!settings.watermark} onChange={(v) => setSettings({ ...settings, watermark: v })}>
                      Имя ученика поверх вопросов
                    </Check>
                    <div className="hint indent">Бледный узор: на снимке экрана видно, чей он. Самому снимку не мешает.</div>
                    <Check checked={probeOn} onChange={setProbeOn}>
                      Замечать интернет на телефонах
                    </Check>
                    {probeOn && (
                      <div className="indent probe-site">
                        <label>
                          Сайт для проверки{" "}
                          <input className="input" value={probeSite} spellCheck={false} placeholder="vk.ru" aria-invalid={!probeUrl} aria-describedby="probe-site-hint" onChange={(e) => setProbeSite(e.target.value)} />
                        </label>
                        {probeUrl ? (
                          <div id="probe-site-hint" className="hint">Телефоны во время работы обращаются к {probeSite.trim().replace(/^https:\/\//i, "").split("/")[0]}: ответил — на телефоне есть интернет. Владелец сайта увидит IP, время, браузер и язык телефона; имён и ответов в запросе нет.</div>
                        ) : (
                          <div id="probe-site-hint" className="hint warn-text" role="alert">Впишите сайт в интернете, например vk.ru. Нужен HTTPS; адрес роутера или школьной сети не подойдёт.</div>
                        )}
                      </div>
                    )}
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
                        <div className="hint indent">Работа закончится, когда выйдет время или вы её завершите. До этого балла не видит никто, даже сдавшие: по нему можно подобрать верные ответы. Если идёт другая работа с теми же вопросами, ждать придётся и её. Новая работа или конец урока результаты закроют.</div>
                        <Check checked={settings.showCorrect} onChange={(v) => setSettings({ ...settings, showCorrect: v })}>
                          Разбор по вопросам — со своими ответами и правильными
                        </Check>
                        {settings.showCorrect && (
                          <div className="hint indent">
                            Откроется вместе с баллом.
                          </div>
                        )}
                        {settings.showCorrect && (
                          <Check checked={settings.allowDownload} onChange={(v) => setSettings({ ...settings, allowDownload: v })}>
                            Разрешить сохранить разбор картинкой
                          </Check>
                        )}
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
      {dialog}
    </div>
  );
}
