import { useEffect, useMemo, useRef, useState } from "react";
import type { SchoolClass, Student } from "@testor/shared";
import {
  classCreate,
  classDelete,
  classesList,
  classRename,
  studentDelete,
  studentRename,
  studentsAdd,
  studentsList,
} from "../api";
import { LoadError } from "../components/LoadError";
import { useDialog } from "../components/Dialog";
import { InlineEdit } from "../components/InlineEdit";
import { parseRoster } from "../roster";
import { Icon } from "../components/Icon";
import { count, STUDENTS } from "../text";

/** Классы и списки учеников (общие для всех тестов). */
export function Classes() {
  const [loaded, setClasses] = useState<SchoolClass[] | null>(null);
  const classes = loaded ?? [];
  const [selectedId, setSelectedId] = useState<string | null>(null);
  // Вместе с классом: список одного класса под именем другого показывать нельзя.
  const [roster, setRoster] = useState<{ classId: string; list: Student[] } | null>(null);
  const [error, setError] = useState<string | null>(null);
  // Отдельно от ошибок действий: перечитывание списка не должно их стирать.
  const [classesError, setClassesError] = useState<string | null>(null);
  const [rosterError, setRosterError] = useState<{ classId: string; error: string } | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [newClass, setNewClass] = useState("");
  const [newStudent, setNewStudent] = useState("");
  const [editing, setEditing] = useState<string | null>(null); // id класса или ученика
  const [pasteOpen, setPasteOpen] = useState(false);
  const [dialog, ask] = useDialog();

  const selected = classes.find((c) => c.id === selectedId) ?? null;
  const students = roster && roster.classId === selectedId ? roster.list : null;

  /** Обёртка для команд: ошибку показываем пользователю. */
  const run = async <T,>(action: () => Promise<T>): Promise<T | undefined> => {
    try {
      setError(null);
      return await action();
    } catch (e) {
      setError(String(e));
      return undefined;
    }
  };

  const loadClasses = async () => {
    try {
      const list = await classesList();
      setClasses(list);
      setSelectedId((id) => (id && list.some((c) => c.id === id) ? id : (list[0]?.id ?? null)));
      setClassesError(null);
    } catch (e) {
      setClassesError(String(e));
    }
  };

  // Ответы могут прийти не по порядку: берётся только последний запрошенный.
  const asked = useRef(0);
  const loadStudents = async (classId: string) => {
    const mine = ++asked.current;
    try {
      const list = await studentsList(classId);
      if (mine !== asked.current) return;
      setRoster({ classId, list });
      setRosterError(null);
    } catch (e) {
      if (mine === asked.current) setRosterError({ classId, error: String(e) });
    }
  };

  useEffect(() => {
    loadClasses();
  }, []);

  useEffect(() => {
    setNotice(null);
    if (selectedId) loadStudents(selectedId);
  }, [selectedId]);

  /** После изменения учеников обновляем и список, и счётчики классов. */
  const refresh = async () => {
    if (selectedId) await loadStudents(selectedId);
    await loadClasses();
  };

  const createClass = async () => {
    if (!newClass.trim()) return;
    const c = await run(() => classCreate(newClass));
    if (c) {
      setNewClass("");
      await loadClasses();
      setSelectedId(c.id);
    }
  };

  const removeClass = async () => {
    if (!selected) return;
    const ok = await ask({
      title: `Удалить класс «${selected.name}»?`,
      text: "Класс и список учеников пропадут из программы. Результаты уже проведённых работ останутся в журнале, на вкладке с пометкой «удалён».",
      buttons: [
        { id: "cancel", label: "Отмена" },
        { id: "delete", label: "Удалить", kind: "danger" },
      ],
    });
    if (ok !== "delete") return;
    // Удалился — loadClasses выберет другой; не удалился — класс остаётся на экране.
    await run(() => classDelete(selected.id));
    await loadClasses();
  };

  const addNames = async (names: string[]) => {
    if (!selectedId || !names.length) return false;
    const r = await run(() => studentsAdd(selectedId, names));
    if (!r) return false;
    const parts = [
      r.added.length ? `Добавлено учеников: ${r.added.length}` : "",
      r.skipped.length ? `уже есть в списке: ${r.skipped.join(", ")}` : "",
    ].filter(Boolean);
    const text = parts.join("; ");
    setNotice(text ? text[0].toUpperCase() + text.slice(1) : null);
    await refresh();
    return true;
  };

  const removeStudent = async (s: Student) => {
    const ok = await ask({
      title: `Удалить ученика «${s.name}» из класса?`,
      text: "Результаты уже проведённых работ останутся в журнале с пометкой «удалён из класса».",
      buttons: [
        { id: "cancel", label: "Отмена" },
        { id: "delete", label: "Удалить", kind: "danger" },
      ],
    });
    if (ok !== "delete") return;
    await run(() => studentDelete(s.id));
    await refresh();
  };

  return (
    <div className="classes">
      <aside className="side-list">
        <div className="kicker side-kicker">Классы{loaded && ` · ${classes.length}`}</div>
        <div className="side-items">
          {classes.map((c) =>
            editing === c.id ? (
              <div key={c.id} className="side-item editing">
                <InlineEdit
                  value={c.name}
                  onCancel={() => setEditing(null)}
                  onSave={async (name) => {
                    await run(() => classRename(c.id, name));
                    setEditing(null);
                    await loadClasses();
                  }}
                />
              </div>
            ) : (
              <button
                key={c.id}
                className={c.id === selectedId ? "side-item on" : "side-item"}
                onClick={() => setSelectedId(c.id)}
                onDoubleClick={() => setEditing(c.id)}
                title="Двойной щелчок — переименовать"
              >
                <span className="class-name">{c.name}</span>
                <span className="num muted">{c.studentCount}</span>
              </button>
            ),
          )}
        </div>
        <div className="class-new">
          <input
            className="input"
            placeholder="Новый класс, напр. 7В"
            value={newClass}
            onChange={(e) => setNewClass(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && createClass()}
          />
          <button className="btn btn-secondary btn-icon" onClick={createClass} disabled={!newClass.trim()} title="Создать класс">
            <Icon name="plus" />
          </button>
        </div>
      </aside>

      <main className="class-main">
        <LoadError error={classesError} onRetry={loadClasses} stale={loaded !== null} />
        <LoadError error={rosterError?.classId === selectedId ? (rosterError?.error ?? null) : null} onRetry={() => selectedId && loadStudents(selectedId)} stale={students !== null} />
        {error && (
          <div className="alert" onClick={() => setError(null)}>
            {error}
          </div>
        )}

        {!loaded ? null : !selected ? (
          <div className="title-block">
            <div className="kicker">Классы</div>
            <h1 className="page-title">Классов пока нет</h1>
            <p className="start-text" style={{ maxWidth: 560, marginTop: 12 }}>
              Создайте класс слева и добавьте учеников — одной строкой или вставив готовый список из Word, Excel или
              электронного журнала. Списки нужны для именных уроков: ученик выбирает себя из списка.
            </p>
          </div>
        ) : (
          <>
            <div className="page-head">
              <div className="class-title">
                <h1>{selected.name}</h1>
                <span className="italic muted">{students && (students.length ? count(students.length, STUDENTS) : "нет учеников")}</span>
              </div>
              <div className="page-actions">
                <button className="btn btn-ghost ink" onClick={() => setEditing(selected.id)}>
                  Переименовать
                </button>
                <button className="btn btn-ghost danger" onClick={removeClass}>
                  Удалить класс
                </button>
              </div>
            </div>

            <div className="student-add">
              <label className="underline">
                <Icon name="plus" />
                <input
                  placeholder="Фамилия Имя — Enter, чтобы добавить"
                  value={newStudent}
                  onChange={(e) => setNewStudent(e.target.value)}
                  onKeyDown={async (e) => {
                    if (e.key === "Enter" && newStudent.trim()) {
                      if (await addNames([newStudent])) setNewStudent("");
                    }
                  }}
                />
              </label>
              <button className="btn btn-primary btn-tall" onClick={() => setPasteOpen(true)}>
                <Icon name="list" /> Вставить список…
              </button>
            </div>

            {notice && (
              <div className="notice">
                <Icon name="check" size={12} stroke={2.2} /> {notice}
              </div>
            )}

            {!students ? null : students.length === 0 ? (
              <p className="empty-note">В классе пока нет учеников.</p>
            ) : (
              <div className="class-roster">
                {students.map((s, i) => (
                  <div key={s.id} className="class-student">
                    <span className="class-n num">{i + 1}</span>
                    {editing === s.id ? (
                      <InlineEdit
                        value={s.name}
                        onCancel={() => setEditing(null)}
                        onSave={async (name) => {
                          await run(() => studentRename(s.id, name));
                          setEditing(null);
                          await refresh();
                        }}
                      />
                    ) : (
                      <span className="class-student-name" onDoubleClick={() => setEditing(s.id)}>
                        {s.name}
                      </span>
                    )}
                    <span className="class-tools">
                      <button className="btn btn-icon" title="Исправить" onClick={() => setEditing(s.id)}>
                        <Icon name="pen" />
                      </button>
                      <button className="btn btn-icon" title="Удалить из класса" onClick={() => removeStudent(s)}>
                        <Icon name="x" />
                      </button>
                    </span>
                  </div>
                ))}
              </div>
            )}
          </>
        )}
      </main>

      {pasteOpen && selected && (
        <PasteRoster
          className={selected.name}
          onClose={() => setPasteOpen(false)}
          onAdd={async (names) => {
            const ok = await addNames(names);
            if (ok) setPasteOpen(false);
            return ok;
          }}
        />
      )}
      {dialog}
    </div>
  );
}

/** T07: вставка списка учеников — вставлено слева, распознано справа. */
function PasteRoster({
  className,
  onAdd,
  onClose,
}: {
  className: string;
  /** false — не добавились: вставленное остаётся в окне. */
  onAdd: (names: string[]) => Promise<boolean>;
  onClose: () => void;
}) {
  const [text, setText] = useState("");
  const names = useMemo(() => parseRoster(text), [text]);
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const add = async () => {
    setBusy(true);
    setFailed(false);
    if (await onAdd(names)) return;
    setBusy(false);
    setFailed(true);
  };

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  return (
    <div className="backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="sheet roster-sheet" role="dialog" aria-label="Вставить список учеников">
        <div className="title-block" style={{ display: "flex", flexDirection: "column", gap: 6 }}>
          <div className="kicker">Класс {className}</div>
          <h2 style={{ fontSize: 32 }}>Вставить список учеников</h2>
          <p className="muted" style={{ fontSize: 13, lineHeight: 1.6, maxWidth: 700 }}>
            По одному ученику в строке. Подойдёт копия из Word, таблица из Excel или электронного журнала — номера и
            заголовки уберутся сами. Кто уже есть в классе, повторно не добавится.
          </p>
        </div>
        <div className="paste-cols">
          <div className="paste-col">
            <span className="label">Вставлено</span>
            <textarea
              className="input paste-text"
              autoFocus
              value={text}
              onChange={(e) => setText(e.target.value)}
              placeholder={"Иванов Иван\nПетрова Анна\n…"}
              spellCheck={false}
            />
          </div>
          <div className="paste-col">
            <span className="label">Распознано · {names.length}</span>
            <div className="paste-names">
              {names.map((n, i) => (
                <div key={i}>
                  <span className="ok-text">
                    <Icon name="check" size={12} stroke={2.2} />
                  </span>
                  {n}
                </div>
              ))}
            </div>
          </div>
        </div>
        {failed && <p className="error-text" role="alert">Ученики не добавились. Список остался здесь — попробуйте ещё раз.</p>}
        <div className="sheet-foot">
          <button className="btn btn-secondary btn-tall" onClick={onClose}>
            Отмена
          </button>
          <button className="btn btn-primary btn-tall" disabled={!names.length || busy} onClick={add}>
            {names.length ? `Добавить ${count(names.length, STUDENTS)}` : "Добавить"}
          </button>
        </div>
      </div>
    </div>
  );
}
