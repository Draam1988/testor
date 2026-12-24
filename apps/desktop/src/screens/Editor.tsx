import { useCallback, useEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import type { Difficulty, Question, QuestionHistory, TestDoc } from "@testor/shared";
import { draftLoad, draftRemove, draftSave, libraryList, questionHistory, testSave, testsDir, xlsxExport } from "../api";
import { Icon } from "../components/Icon";
import { count, POINTS, QUESTIONS } from "../text";
import { optionsOf } from "../library";
import { useDialog } from "../components/Dialog";
import { Preview } from "../components/Preview";
import { PrintView } from "../print/PrintView";
import { VariantBar } from "../components/VariantBar";
import { QuestionEditor, type AddImage } from "../components/QuestionEditor";
import { QuestionList } from "../components/QuestionList";
import { QuickInput } from "../components/QuickInput";
import { LaunchWork } from "../components/LaunchWork";
import { DraftSaver } from "../draftSaver";
import { History, singleStringChange } from "../history";
import {
  addVariant,
  attachImage,
  deleteVariant,
  duplicateQuestion,
  duplicateVariant,
  hasVariants,
  mergeVariantView,
  renameVariant,
  variantQuestions,
  viewOfVariant,
  imageToAsset,
  isQuestionEmpty,
  move,
  newQuestion,
  questionIssues,
  shortcutLetter,
  totalPoints,
  uid,
} from "../model";

interface Props {
  initialDoc: TestDoc;
  initialPath: string | null;
  /** Ключ черновика, если тест открыт из списка черновиков. */
  initialDraftKey?: string;
  /** Открыт импортированный тест: считается несохранённым. */
  initialDirty?: boolean;
  /** Файл, открытый двойным щелчком при открытом редакторе: откроется после этого теста. */
  waitingFile?: string | null;
  /** Тест сохранён в этот файл. */
  onPath?: (path: string) => void;
  onClose: () => void;
  /** Тест раздан — редактор закрывается, открывается урок. */
  onDistributed: () => void;
}

export function Editor({ initialDoc, initialPath, initialDraftKey, initialDirty, waitingFile, onPath, onClose, onDistributed }: Props) {
  // Полный тест (со всеми вариантами) и выбранный вариант; редактор работает с `doc` — вопросами выбранного варианта.
  const [fullDoc, setDoc] = useState(initialDoc);
  const [variantId, setVariantId] = useState<string | null>(initialDoc.variants[0]?.id ?? null);
  const activeVariant = hasVariants(fullDoc) ? (fullDoc.variants.find((v) => v.id === variantId)?.id ?? fullDoc.variants[0].id) : null;
  const doc = viewOfVariant(fullDoc, activeVariant);
  const activeRef = useRef(activeVariant);
  activeRef.current = activeVariant;
  const [path, setPath] = useState(initialPath);
  const [selectedId, setSelectedId] = useState(initialDoc.questions[0]?.id ?? "");
  const [preview, setPreview] = useState(false);
  const [printing, setPrinting] = useState(false);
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
  const [rev, setRev] = useState(initialDirty ? 1 : 0);
  // Номер правки меняется сразу, а не при перерисовке: уход из редактора сверяет его в тот же миг.
  const revRef = useRef(rev);
  const bumpRev = () => {
    revRef.current += 1;
    setRev(revRef.current);
  };
  const [savedRev, setSavedRev] = useState(0);
  const dirty = rev !== savedRev;

  // Текущий документ и история правок (отмена / повтор). docRef обновляется сразу, до перерисовки.
  const docRef = useRef(initialDoc);
  const history = useRef(new History<TestDoc>(initialDoc));

  /** Любая правка теста; `group` — ключ поля: набор текста в нём объединяется в один шаг отмены. */
  const update = (fn: (d: TestDoc) => TestDoc, group?: string) => {
    const full = docRef.current;
    const vid = hasVariants(full) ? (activeRef.current ?? full.variants[0].id) : null;
    commit(mergeVariantView(full, vid, fn(viewOfVariant(full, vid))), group);
  };

  /** Правка всего теста сразу (варианты). */
  const commit = (next: TestDoc, group?: string) => {
    docRef.current = next;
    history.current.push(next, { group });
    setDoc(next);
    bumpRev();
  };

  /** Отмена / повтор: после них выбранный вопрос приводится в порядок. */
  const travel = (redo: boolean) => {
    const before = docRef.current;
    const value = redo ? history.current.redo() : history.current.undo();
    if (!value) return;
    docRef.current = value;
    setDoc(value);
    bumpRev();
    const had = new Set(before.questions.map((q) => q.id));
    const appeared = value.questions.find((q) => !had.has(q.id));
    if (appeared) {
      setSelectedId(appeared.id);
      // Вернулся вопрос из другого варианта — переключаемся на него.
      const owner = value.variants.find((v) => v.questionIds.includes(appeared.id));
      if (owner) setVariantId(owner.id);
    } else if (!value.questions.some((q) => q.id === selectedId)) {
      const i = Math.min(Math.max(0, before.questions.findIndex((q) => q.id === selectedId)), value.questions.length - 1);
      setSelectedId(value.questions[i]?.id ?? "");
    }
  };

  // ── Варианты теста ──────────────────────────────────────────────────────

  const goVariant = (id: string) => {
    setVariantId(id);
    setSelectedId(variantQuestions(docRef.current, id)[0]?.id ?? "");
  };
  const addNewVariant = () => {
    const r = addVariant(docRef.current);
    commit(r.doc);
    goVariant(r.id);
  };
  const duplicateCurrentVariant = () => {
    const r = duplicateVariant(docRef.current, activeRef.current);
    commit(r.doc);
    goVariant(r.id);
  };
  const removeVariant = async (id: string) => {
    const v = docRef.current.variants.find((x) => x.id === id);
    const ok = await ask({
      title: `Удалить «${v?.name ?? "вариант"}»?`,
      text: "Вместе с ним удалятся все его вопросы. Остальные варианты не изменятся.",
      buttons: [
        { id: "cancel", label: "Отмена" },
        { id: "delete", label: "Удалить", kind: "danger" },
      ],
    });
    if (ok !== "delete") return;
    const next = deleteVariant(docRef.current, id);
    commit(next);
    goVariant(hasVariants(next) ? next.variants[0].id : "");
    if (!hasVariants(next)) setSelectedId(next.questions[0]?.id ?? "");
  };

  // Подсказки из журнала: как решали вопросы в прошлых работах с этим файлом.
  const [hints, setHints] = useState<Record<string, QuestionHistory>>({});
  const loadHints = useCallback((p: string | null) => {
    if (!p) return;
    questionHistory(p, docRef.current)
      .then((list) => setHints(Object.fromEntries(list.map((h) => [h.questionId, h]))))
      .catch(() => {});
  }, []);
  useEffect(() => {
    loadHints(initialPath);
  }, []);

  // ── Черновик: автосохранение правок на случай сбоя ──────────────────────
  /** Ключ черновика: путь файла, пока тест не сохранён — "new:…". */
  const draftKey = useRef(initialPath ?? initialDraftKey ?? `new:${uid()}`);
  const draftSaver = useRef(new DraftSaver());
  const savingRef = useRef(false);
  const [draftError, setDraftError] = useState(false);

  const index = Math.max(0, doc.questions.findIndex((q) => q.id === selectedId));
  const question = doc.questions[index];

  const setQuestion = (q: Question) => {
    const prev = docRef.current.questions.find((x) => x.id === q.id);
    const path = prev ? singleStringChange(prev, q) : null;
    update((d) => ({ ...d, questions: d.questions.map((x) => (x.id === q.id ? q : x)) }), path ? `${q.id}${path}` : undefined);
  };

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
    // Пока спрашивали, тест мог измениться (дошла картинка): убираем вопрос из нынешнего.
    let questions: Question[] = [];
    update((d) => {
      const rest = d.questions.filter((q) => q.id !== question.id);
      questions = rest.length ? rest : [newQuestion()];
      return { ...d, questions };
    });
    setSelectedId(questions[Math.min(index, questions.length - 1)].id);
  };

  /** Картинки, которые ещё сжимаются: сохранение и уход их дожидаются. */
  const images = useRef(new Set<Promise<void>>());
  const imagesReady = () => Promise.all(images.current);
  const addImage = (questionId: string, file: File, attach: Parameters<AddImage>[1]) => {
    const adding = placeImage(questionId, file, attach).finally(() => images.current.delete(adding));
    images.current.add(adding);
  };
  const placeImage = async (questionId: string, file: File, attach: Parameters<AddImage>[1]) => {
    try {
      const asset = await imageToAsset(file);
      // Пока картинка сжималась, могли сменить вопрос или вариант: правится весь тест, какой он сейчас.
      const next = attachImage(docRef.current, questionId, asset, attach);
      if (next !== docRef.current) commit(next);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };

  // ── Сохранение ─────────────────────────────────────────────────────────

  const savedRevRef = useRef(savedRev);
  savedRevRef.current = savedRev;

  const save = useCallback(
    async (asNew = false): Promise<boolean> => {
      await imagesReady();
      if (!docRef.current.title.trim()) {
        setError("Введите название теста — по нему тест ищут в библиотеке и узнают ученики.");
        // Окно «Сохранить?» ещё закрывается, поля под ним пока недоступны.
        setTimeout(() => titleRef.current?.focus());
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
      if (savingRef.current) return false;
      savingRef.current = true;
      setSaving(true);
      const startedRev = revRef.current;
      try {
        await draftSaver.current.wait();
        const saved = await testSave(target, docRef.current);
        // Метаданные файла меняются без шага истории.
        const stamped = { ...docRef.current, createdAt: saved.createdAt, updatedAt: saved.updatedAt };
        docRef.current = stamped;
        history.current.replace(stamped);
        setDoc(stamped);
        setPath(target);
        onPath?.(target);
        // Файл сохранён — черновик больше не нужен (и черновик нового теста тоже).
        const oldKey = draftKey.current;
        draftKey.current = target;
        await draftRemove(oldKey).catch(() => {});
        if (target !== oldKey) await draftRemove(target).catch(() => {});
        draftSaver.current.reset();
        setDraftError(false);
        setSavedRev(startedRev);
        setError(null);
        loadHints(target);
        return true;
      } catch (e) {
        setError(`Не удалось сохранить: ${e}`);
        return false;
      } finally {
        savingRef.current = false;
        setSaving(false);
      }
    },
    [path, onPath],
  );

  /** Спрашивает о несохранённых изменениях. true — можно уходить. */
  const confirmLeave = useCallback(async () => {
    await imagesReady();
    if (revRef.current === savedRevRef.current) return true;
    const choice = await ask(
      path
        ? {
            title: "Сохранить изменения в тесте?",
            text: "Если не сохранить, изменения пропадут.",
            buttons: [
              { id: "cancel", label: "Отмена" },
              { id: "discard", label: "Не сохранять", kind: "danger" },
              { id: "save", label: "Сохранить", kind: "primary" },
            ],
          }
        : {
            // Теста нет нигде, кроме черновика: «не сохранять» значило бы удалить его целиком.
            title: "Тест ещё не сохранён в файл",
            text: "Его можно оставить в черновиках — они в начале раздела «Тесты».",
            buttons: [
              { id: "cancel", label: "Отмена" },
              { id: "discard", label: "Удалить", kind: "danger" },
              { id: "keep", label: "В черновики" },
              { id: "save", label: "Сохранить", kind: "primary" },
            ],
          },
    );
    if (choice === "save") {
      const rev = revRef.current;
      // Правка, сделанная, пока файл записывался, в него не попала — редактор остаётся открытым.
      return (await save()) && revRef.current === rev;
    }
    if (choice === "keep") {
      try {
        await draftSaver.current.wait();
        const d = docRef.current;
        await draftSave({ key: draftKey.current, title: d.title, savedAt: Date.now(), doc: d });
        return true;
      } catch (e) {
        setError(`Черновик не сохранился: ${e}`);
        return false;
      }
    }
    // Учитель сам отказался от правок — черновик тоже не нужен.
    if (choice === "discard") {
      savingRef.current = true;
      await draftSaver.current.wait();
      await draftRemove(draftKey.current).catch(() => {});
    }
    return choice === "discard";
  }, [ask, save, path]);

  // Горячие клавиши: Cmd/Ctrl+S — сохранить, +Shift — сохранить как; Cmd/Ctrl+Z — отмена, +Shift / Ctrl+Y — повтор.
  const travelRef = useRef(travel);
  travelRef.current = travel;
  // Поверх редактора открыто окно: сочетания клавиш относятся к нему, а не к тесту под ним. Сам редактор
  // на это время недоступен (inert): стек отмены у браузера один на страницу и достал бы до его полей.
  const isCovered = !!dialog || distributing || quickInput || printing || preview;
  const covered = useRef(false);
  covered.current = isCovered;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!(e.metaKey || e.ctrlKey)) return;
      const key = shortcutLetter(e);
      if (key === "s") {
        e.preventDefault();
        if (!covered.current) save(e.shiftKey);
      } else if (key === "z" || key === "y") {
        // Редактор формулы (MathLive) ведёт свою отмену.
        const target = e.target as HTMLElement | null;
        if (target?.closest?.(".formula-pop")) return;
        if (covered.current) {
          // В текстовых полях окна — своя отмена; вне их — никакой, иначе она достанется полям под окном.
          if (!target?.matches?.("textarea, input:not([type=checkbox], [type=radio])")) e.preventDefault();
          return;
        }
        // Перехватываем и в полях ввода: иначе отмена поля и история теста разойдутся.
        e.preventDefault();
        travelRef.current(key === "y" || e.shiftKey);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [save]);

  useEffect(() => {
    let alive = true;
    const timer = setInterval(() => {
      if (savingRef.current || revRef.current === savedRevRef.current) return;
      const d = docRef.current;
      const draft = { key: draftKey.current, title: d.title, savedAt: Date.now(), doc: d };
      draftSaver.current.save(revRef.current, () => draftSave(draft))
        .then(() => { if (alive) setDraftError(false); })
        .catch(() => { if (alive) setDraftError(true); });
    }, 5000);
    return () => { alive = false; clearInterval(timer); };
  }, []);

  // При открытии файла: есть свежий черновик — предложить восстановить.
  useEffect(() => {
    if (!initialPath) return;
    let alive = true;
    draftLoad(initialPath)
      .then(async (draft) => {
        if (!alive || !draft || draft.savedAt <= initialDoc.updatedAt) {
          if (draft && alive) draftRemove(initialPath).catch(() => {});
          return;
        }
        const when = new Date(draft.savedAt).toLocaleString("ru-RU", { day: "numeric", month: "long", hour: "2-digit", minute: "2-digit" });
        const choice = await ask({
          title: "Восстановить несохранённые изменения?",
          text: `Есть изменения от ${when}, которые не были сохранены.`,
          buttons: [
            { id: "drop", label: "Удалить черновик" },
            { id: "restore", label: "Восстановить", kind: "primary" },
          ],
        });
        if (!alive) return;
        if (choice === "restore") {
          docRef.current = draft.doc;
          history.current = new History<TestDoc>(draft.doc);
          setDoc(draft.doc);
          setSelectedId(draft.doc.questions[0]?.id ?? "");
          bumpRev();
        } else {
          draftRemove(initialPath).catch(() => {});
        }
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, []);

  // Закрытие окна с несохранёнными изменениями.
  useEffect(() => {
    const win = getCurrentWindow();
    const unlisten = win.onCloseRequested(async (e) => {
      if (revRef.current === savedRevRef.current && !images.current.size) return;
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
    await imagesReady();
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

  /** Весь тест (все варианты и картинки) — в один файл Excel. */
  const exportExcel = async () => {
    const name = docRef.current.title.trim().replace(/[\\/:*?"<>|]/g, "_") || "Тест";
    const chosen = await saveDialog({
      title: "Экспорт в Excel",
      defaultPath: `${await testsDir()}/${name}.xlsx`,
      filters: [{ name: "Таблица Excel", extensions: ["xlsx"] }],
    });
    if (!chosen) return;
    try {
      await xlsxExport(docRef.current, chosen.toLowerCase().endsWith(".xlsx") ? chosen : `${chosen}.xlsx`);
      setError(null);
    } catch (e) {
      setError(`Не удалось сохранить таблицу: ${e}`);
    }
  };

  const back = async () => {
    if (await confirmLeave()) onClose();
  };

  // Замечания — по всему тесту, у вариантов — с названием варианта.
  const problemLabels = hasVariants(fullDoc)
    ? fullDoc.variants.flatMap((v) =>
        variantQuestions(fullDoc, v.id)
          .map((q, i) => (questionIssues(q).length ? `${v.name}, вопрос ${i + 1}` : ""))
          .filter(Boolean),
      )
    : doc.questions.map((q, i) => (questionIssues(q).length ? `Вопрос ${i + 1}` : "")).filter(Boolean);

  return (
    <div className="editor">
      <header className="editor-head" inert={isCovered}>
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
          onChange={(e) => update((d) => ({ ...d, title: e.target.value }), "title")}
        />
        <span className="muted editor-stats">
          {count(doc.questions.length, QUESTIONS)} · {count(totalPoints(doc), POINTS)}
        </span>
        <span className={dirty ? "save-status dirty" : "save-status"}>{saving ? "· сохраняю…" : dirty ? "· не сохранено" : path ? "" : "· новый тест"}</span>
        <div className="editor-actions">
          <button className="btn btn-icon" onClick={() => travel(false)} disabled={!history.current.canUndo} title="Отменить (Cmd/Ctrl+Z)">
            <Icon name="undo" />
          </button>
          <button className="btn btn-icon" onClick={() => travel(true)} disabled={!history.current.canRedo} title="Повторить (Cmd/Ctrl+Shift+Z)">
            <Icon name="redo" />
          </button>
          <button className="btn btn-ghost ink" onClick={exportExcel} title="Весь тест в один файл Excel — для правки и передачи коллегам">
            В Excel…
          </button>
          <button className="btn btn-ghost ink" onClick={() => setPrinting(true)} title="Печать теста и ключа ответов">
            Печать…
          </button>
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

      <div className="editor-meta" inert={isCovered}>
        <label className="meta-field">
          <span className="label">Предмет</span>
          <input
            className="underline-input"
            style={{ width: 180 }}
            list="subjects"
            placeholder="например, Математика"
            value={doc.subject}
            onChange={(e) => update((d) => ({ ...d, subject: e.target.value }), "subject")}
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
            onChange={(e) => update((d) => ({ ...d, gradeLevel: e.target.value }), "grade")}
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
        {problemLabels.length > 0 && (
          <span className="meta-warn">
            <Icon name="alert" size={14} />
            {problemLabels.length === 1
              ? `${problemLabels[0]} требует внимания.`
              : `Требуют внимания: ${problemLabels.slice(0, 4).join("; ")}${problemLabels.length > 4 ? "…" : ""}.`}{" "}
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

      {draftError && <div className="alert" role="alert">Черновик не удалось сохранить. Повторю автоматически; можно сохранить тест вручную.</div>}
      {waitingFile && <div className="alert" role="status">«{waitingFile}» откроется, когда вы закроете этот тест.</div>}
      {error && (
        <div className="alert editor-alert" onClick={() => setError(null)}>
          {error}
        </div>
      )}

      <div inert={isCovered}>
        <VariantBar
          variants={fullDoc.variants}
          activeId={activeVariant}
          onSelect={goVariant}
          onAdd={addNewVariant}
          onDuplicate={duplicateCurrentVariant}
          onRename={(id, name) => commit(renameVariant(docRef.current, id, name), `variant.${id}`)}
          onDelete={removeVariant}
        />
      </div>

      <div className="editor-body" inert={isCovered}>
        <QuestionList
          questions={doc.questions}
          selectedId={question?.id ?? ""}
          onSelect={setSelectedId}
          hints={hints}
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
            addImage={(file, attach) => addImage(question.id, file, attach)}
            onDuplicate={duplicate}
            onDelete={remove}
            autoFocus={question.id === addedId}
            hint={hints[question.id]}
          />
        )}
      </div>

      {distributing && (
        <LaunchWork
          doc={fullDoc}
          path={path}
          onClose={() => setDistributing(false)}
          onLaunched={() => {
            setDistributing(false);
            onDistributed();
          }}
        />
      )}
      {quickInput && <QuickInput onAdd={addParsed} onClose={() => setQuickInput(false)} />}
      {printing && <PrintView doc={fullDoc} onClose={() => setPrinting(false)} />}
      {preview && <Preview doc={doc} startIndex={index} onClose={() => setPreview(false)} />}
      {dialog}
    </div>
  );
}
