import { useCallback, useEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import type { Difficulty, Question, TestDoc } from "@testor/shared";
import { libraryList, testSave, testsDir } from "../api";
import { Icon } from "../components/Icon";
import { count, POINTS, QUESTIONS } from "../text";
import { optionsOf } from "../library";
import { useDialog } from "../components/Dialog";
import { Preview } from "../components/Preview";
import { QuestionEditor } from "../components/QuestionEditor";
import { QuestionList } from "../components/QuestionList";
import { QuickInput } from "../components/QuickInput";
import { LaunchWork } from "../components/LaunchWork";
import {
  duplicateQuestion,
  imageToAsset,
  isQuestionEmpty,
  move,
  newQuestion,
  questionIssues,
  totalPoints,
  uid,
} from "../model";

interface Props {
  initialDoc: TestDoc;
  initialPath: string | null;
  onClose: () => void;
  /** Тест раздан — редактор закрывается, открывается урок. */
  onDistributed: () => void;
}

export function Editor({ initialDoc, initialPath, onClose, onDistributed }: Props) {
  const [doc, setDoc] = useState(initialDoc);
  const [path, setPath] = useState(initialPath);
  const [selectedId, setSelectedId] = useState(initialDoc.questions[0]?.id ?? "");
  const [preview, setPreview] = useState(false);
  const [addedId, setAddedId] = useState<string | null>(null);
  const [quickInput, setQuickInput] = useState(false);
  const [distributing, setDistributing] = useState(false);
  const titleRef = useRef<HTMLInputElement>(null);
  // Подсказки для полей «Предмет» и «Класс» — из уже существующих тестов.
  const [suggest, setSuggest] = useState<{ subjects: string[]; grades: string[] }>({ subjects: [], grades: [] });
  useEffect(() => {
    libraryList()
      .then((items) => setSuggest({ subjects: optionsOf(items, "subject"), grades: optionsOf(items, "gradeLevel") }))
      .catch(() => {});
  }, []);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [dialog, ask] = useDialog();

  // Номер правки: изменения, сделанные во время сохранения, не должны считаться сохранёнными.
  const [rev, setRev] = useState(0);
  const [savedRev, setSavedRev] = useState(0);
  const dirty = rev !== savedRev;

  const update = (fn: (d: TestDoc) => TestDoc) => {
    setDoc(fn);
    setRev((r) => r + 1);
  };

  const index = Math.max(0, doc.questions.findIndex((q) => q.id === selectedId));
  const question = doc.questions[index];

  const setQuestion = (q: Question) =>
    update((d) => ({ ...d, questions: d.questions.map((x) => (x.id === q.id ? q : x)) }));

  const addQuestion = () => {
    // Новый вопрос того же типа, что и текущий — удобно при наборе однотипных.
    const q = newQuestion(question?.type);
    update((d) => {
      const questions = d.questions.slice();
      questions.splice(index + 1, 0, q);
      return { ...d, questions };
    });
    setSelectedId(q.id);
    setAddedId(q.id);
  };

  /** Вопросы из быстрого ввода: в конец теста, а единственный пустой вопрос заменяется. */
  const addParsed = (parsed: Question[]) => {
    update((d) => {
      const keep = d.questions.length === 1 && isQuestionEmpty(d.questions[0]) ? [] : d.questions;
      return { ...d, questions: [...keep, ...parsed] };
    });
    setSelectedId(parsed[0].id);
    setQuickInput(false);
  };

  const duplicate = () => {
    const q = duplicateQuestion(question);
    update((d) => {
      const questions = d.questions.slice();
      questions.splice(index + 1, 0, q);
      return { ...d, questions };
    });
    setSelectedId(q.id);
  };

  const remove = async () => {
    if (!isQuestionEmpty(question)) {
      const ok = await ask({
        title: `Удалить вопрос ${index + 1}?`,
        buttons: [
          { id: "cancel", label: "Отмена" },
          { id: "delete", label: "Удалить", kind: "danger" },
        ],
      });
      if (ok !== "delete") return;
    }
    const rest = doc.questions.filter((q) => q.id !== question.id);
    const questions = rest.length ? rest : [newQuestion()];
    update((d) => ({ ...d, questions }));
    setSelectedId(questions[Math.min(index, questions.length - 1)].id);
  };

  const addImage = async (file: File) => {
    try {
      const asset = await imageToAsset(file);
      const id = uid();
      update((d) => ({ ...d, assets: { ...d.assets, [id]: asset } }));
      return id;
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      return null;
    }
  };

  // ── Сохранение ─────────────────────────────────────────────────────────

  const docRef = useRef(doc);
  docRef.current = doc;
  const revRef = useRef(rev);
  revRef.current = rev;
  const savedRevRef = useRef(savedRev);
  savedRevRef.current = savedRev;

  const save = useCallback(
    async (asNew = false): Promise<boolean> => {
      if (!docRef.current.title.trim()) {
        setError("Введите название теста — по нему тест ищут в библиотеке и узнают ученики.");
        titleRef.current?.focus();
        return false;
      }
      let target = path;
      if (!target || asNew) {
        const name = docRef.current.title.trim().replace(/[\\/:*?"<>|]/g, "_");
        const chosen = await saveDialog({
          title: "Сохранить тест",
          defaultPath: `${await testsDir()}/${name}.test`,
          filters: [{ name: "Тест", extensions: ["test"] }],
        });
        if (!chosen) return false;
        target = chosen.toLowerCase().endsWith(".test") ? chosen : `${chosen}.test`;
      }
      setSaving(true);
      const startedRev = revRef.current;
      try {
        const saved = await testSave(target, docRef.current);
        setDoc((d) => ({ ...d, createdAt: saved.createdAt, updatedAt: saved.updatedAt }));
        setPath(target);
        setSavedRev(startedRev);
        setError(null);
        return true;
      } catch (e) {
        setError(`Не удалось сохранить: ${e}`);
        return false;
      } finally {
        setSaving(false);
      }
    },
    [path],
  );

  /** Спрашивает о несохранённых изменениях. true — можно уходить. */
  const confirmLeave = useCallback(async () => {
    if (revRef.current === savedRevRef.current) return true;
    const choice = await ask({
      title: "Сохранить изменения в тесте?",
      text: "Если не сохранить, изменения пропадут.",
      buttons: [
        { id: "cancel", label: "Отмена" },
        { id: "discard", label: "Не сохранять", kind: "danger" },
        { id: "save", label: "Сохранить", kind: "primary" },
      ],
    });
    if (choice === "save") return save();
    return choice === "discard";
  }, [ask, save]);

  // Горячие клавиши: Cmd/Ctrl+S — сохранить, +Shift — сохранить как.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "s") {
        e.preventDefault();
        save(e.shiftKey);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [save]);

  // Закрытие окна с несохранёнными изменениями.
  useEffect(() => {
    const win = getCurrentWindow();
    const unlisten = win.onCloseRequested(async (e) => {
      if (revRef.current === savedRevRef.current) return;
      e.preventDefault();
      if (await confirmLeave()) await win.destroy();
    });
    return () => {
      unlisten.then((f) => f());
    };
  }, [confirmLeave]);

  // Заголовок окна: название теста и отметка о несохранённых изменениях.
  useEffect(() => {
    const title = `${doc.title.trim() || "Новый тест"}${dirty ? " •" : ""} — Тестор`;
    getCurrentWindow().setTitle(title).catch(() => {});
  }, [doc.title, dirty]);

  /** «Раздать»: несохранённые изменения раздаются как есть, но сначала предлагаем сохранить. */
  const distribute = async () => {
    if (revRef.current !== savedRevRef.current) {
      const choice = await ask({
        title: "Сохранить тест перед раздачей?",
        text: "Ученики получат тест в текущем виде в любом случае.",
        buttons: [
          { id: "cancel", label: "Отмена" },
          { id: "skip", label: "Не сохранять" },
          { id: "save", label: "Сохранить", kind: "primary" },
        ],
      });
      if (choice === null || choice === "cancel") return;
      if (choice === "save" && !(await save())) return;
    }
    setDistributing(true);
  };

  const back = async () => {
    if (await confirmLeave()) onClose();
  };

  const problemNums = doc.questions.map((q, i) => (questionIssues(q).length ? i + 1 : 0)).filter(Boolean);

  return (
    <div className="editor">
      <header className="editor-head">
        <button className="btn btn-ghost ink" onClick={back} title="К библиотеке тестов">
          <Icon name="back" /> Тесты
        </button>
        <span className="vrule" />
        <input
          ref={titleRef}
          className="title-input"
          placeholder="Название теста"
          value={doc.title}
          autoFocus={!doc.title}
          onChange={(e) => update((d) => ({ ...d, title: e.target.value }))}
        />
        <span className="muted editor-stats">
          {count(doc.questions.length, QUESTIONS)} · {count(totalPoints(doc), POINTS)}
        </span>
        <span className={dirty ? "save-status dirty" : "save-status"}>{saving ? "· сохраняю…" : dirty ? "· не сохранено" : path ? "" : "· новый тест"}</span>
        <div className="editor-actions">
          <button className="btn btn-ghost ink" onClick={() => setPreview(true)}>
            <Icon name="eye" /> Предпросмотр
          </button>
          <button className="btn btn-ghost ink" onClick={() => save(true)} title="Сохранить как… (Cmd/Ctrl+Shift+S)">
            Сохранить как…
          </button>
          <button className="btn btn-secondary" onClick={() => save()} disabled={saving} title="Cmd/Ctrl+S">
            Сохранить
          </button>
          <button className="btn btn-primary" onClick={distribute} title="Раздать тест ученикам по QR-коду">
            Раздать <Icon name="arrow" />
          </button>
        </div>
      </header>

      <div className="editor-meta">
        <label className="meta-field">
          <span className="label">Предмет</span>
          <input
            className="underline-input"
            style={{ width: 180 }}
            list="subjects"
            placeholder="например, Математика"
            value={doc.subject}
            onChange={(e) => update((d) => ({ ...d, subject: e.target.value }))}
          />
        </label>
        <label className="meta-field">
          <span className="label">Класс</span>
          <input
            className="underline-input"
            style={{ width: 60 }}
            list="grades"
            placeholder="5"
            value={doc.gradeLevel}
            onChange={(e) => update((d) => ({ ...d, gradeLevel: e.target.value }))}
          />
        </label>
        <div className="meta-field">
          <span className="label">Сложность</span>
          <div className="seg" role="radiogroup" aria-label="Сложность">
            {(
              [
                ["", "—"],
                ["basic", "базовый"],
                ["medium", "средний"],
                ["hard", "сложный"],
              ] as [Difficulty, string][]
            ).map(([id, label]) => (
              <button
                key={id || "none"}
                role="radio"
                aria-checked={doc.difficulty === id}
                className={doc.difficulty === id ? "on" : ""}
                onClick={() => update((d) => ({ ...d, difficulty: id }))}
              >
                {label}
              </button>
            ))}
          </div>
        </div>
        {problemNums.length > 0 && (
          <span className="meta-warn">
            <Icon name="alert" size={14} />
            {problemNums.length === 1
              ? `Вопрос ${problemNums[0]} требует внимания.`
              : `Вопросы ${problemNums.join(", ")} требуют внимания.`}{" "}
            Сохранить можно, раздать — нет.
          </span>
        )}
        <datalist id="subjects">
          {suggest.subjects.map((x) => (
            <option key={x} value={x} />
          ))}
        </datalist>
        <datalist id="grades">
          {suggest.grades.map((x) => (
            <option key={x} value={x} />
          ))}
        </datalist>
      </div>

      {error && (
        <div className="alert editor-alert" onClick={() => setError(null)}>
          {error}
        </div>
      )}

      <div className="editor-body">
        <QuestionList
          questions={doc.questions}
          selectedId={question?.id ?? ""}
          onSelect={setSelectedId}
          onReorder={(from, to) => update((d) => ({ ...d, questions: move(d.questions, from, to) }))}
          onAdd={addQuestion}
          onQuickInput={() => setQuickInput(true)}
        />
        {question && (
          <QuestionEditor
            key={question.id}
            question={question}
            index={index}
            total={doc.questions.length}
            assets={doc.assets}
            onChange={setQuestion}
            addImage={addImage}
            onDuplicate={duplicate}
            onDelete={remove}
            autoFocus={question.id === addedId}
          />
        )}
      </div>

      {distributing && (
        <LaunchWork
          doc={doc}
          path={path}
          onClose={() => setDistributing(false)}
          onLaunched={() => {
            setDistributing(false);
            onDistributed();
          }}
        />
      )}
      {quickInput && <QuickInput onAdd={addParsed} onClose={() => setQuickInput(false)} />}
      {preview && <Preview doc={doc} startIndex={index} onClose={() => setPreview(false)} />}
      {dialog}
    </div>
  );
}
