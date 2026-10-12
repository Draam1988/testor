import { useEffect, useMemo, useState } from "react";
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
import { useDialog } from "../components/Dialog";
import { InlineEdit } from "../components/InlineEdit";
import { parseRoster } from "../roster";

/** Классы и списки учеников (общие для всех тестов). */
export function Classes() {
  const [classes, setClasses] = useState<SchoolClass[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [students, setStudents] = useState<Student[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [newClass, setNewClass] = useState("");
  const [newStudent, setNewStudent] = useState("");
  const [editing, setEditing] = useState<string | null>(null); // id класса или ученика
  const [pasteOpen, setPasteOpen] = useState(false);
  const [dialog, ask] = useDialog();

  const selected = classes.find((c) => c.id === selectedId) ?? null;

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

  const loadClasses = () =>
    run(async () => {
      const list = await classesList();
      setClasses(list);
      setSelectedId((id) => (id && list.some((c) => c.id === id) ? id : (list[0]?.id ?? null)));
    });

  const loadStudents = (classId: string) => run(async () => setStudents(await studentsList(classId)));

  useEffect(() => {
    loadClasses();
  }, []);

  useEffect(() => {
    setNotice(null);
    if (selectedId) loadStudents(selectedId);
    else setStudents([]);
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
      text: "Класс и список учеников пропадут из программы. Результаты уже проведённых работ сохранятся в журнале.",
      buttons: [
        { id: "cancel", label: "Отмена" },
        { id: "delete", label: "Удалить", kind: "danger" },
      ],
    });
    if (ok !== "delete") return;
    await run(() => classDelete(selected.id));
    setSelectedId(null);
    await loadClasses();
  };

  const addNames = async (names: string[]) => {
    if (!selectedId || !names.length) return;
    const r = await run(() => studentsAdd(selectedId, names));
    if (!r) return;
    const parts = [
      r.added.length ? `Добавлено учеников: ${r.added.length}` : "",
      r.skipped.length ? `уже есть в списке: ${r.skipped.join(", ")}` : "",
    ].filter(Boolean);
    const text = parts.join("; ");
    setNotice(text ? text[0].toUpperCase() + text.slice(1) : null);
    await refresh();
  };

  const removeStudent = async (s: Student) => {
    const ok = await ask({
      title: `Удалить ученика «${s.name}» из класса?`,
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
      <aside className="class-list">
        <div className="qlist-head">Классы: {classes.length}</div>
        <ul>
          {classes.map((c) =>
            editing === c.id ? (
              <li key={c.id}>
                <InlineEdit
                  value={c.name}
                  onCancel={() => setEditing(null)}
                  onSave={async (name) => {
                    await run(() => classRename(c.id, name));
                    setEditing(null);
                    await loadClasses();
                  }}
                />
              </li>
            ) : (
              <li
                key={c.id}
                className={c.id === selectedId ? "selected" : ""}
                onClick={() => setSelectedId(c.id)}
                onDoubleClick={() => setEditing(c.id)}
                title="Двойной щелчок — переименовать"
              >
                <span className="class-name">{c.name}</span>
                <span className="class-count">{c.studentCount}</span>
              </li>
            ),
          )}
        </ul>
        <div className="class-new">
          <input
            placeholder="Новый класс, например 5А"
            value={newClass}
            onChange={(e) => setNewClass(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && createClass()}
          />
          <button onClick={createClass} disabled={!newClass.trim()}>
            +
          </button>
        </div>
      </aside>

      <main className="class-main">
        {error && (
          <div className="alert" onClick={() => setError(null)}>
            {error}
          </div>
        )}

        {!selected ? (
          <div className="empty-state">
            <h2>Классов пока нет</h2>
            <p className="muted">
              Создайте класс слева и добавьте учеников — одной строкой или вставив готовый список из Word, Excel или
              электронного журнала. Списки нужны для именных работ: ученик выбирает себя из списка.
            </p>
          </div>
        ) : (
          <>
            <div className="class-head">
              <h2>{selected.name}</h2>
              <span className="muted">учеников: {students.length}</span>
              <span className="spacer" />
              <button className="ghost" onClick={() => setEditing(selected.id)}>
                Переименовать
              </button>
              <button className="ghost danger" onClick={removeClass}>
                Удалить класс
              </button>
            </div>

            <div className="student-add">
              <input
                placeholder="Фамилия Имя — Enter, чтобы добавить"
                value={newStudent}
                onChange={(e) => setNewStudent(e.target.value)}
                onKeyDown={async (e) => {
                  if (e.key === "Enter" && newStudent.trim()) {
                    await addNames([newStudent]);
                    setNewStudent("");
                  }
                }}
              />
              <button className="primary" onClick={() => setPasteOpen(true)}>
                Вставить список…
              </button>
            </div>

            {notice && <div className="notice">{notice}</div>}

            {students.length === 0 ? (
              <p className="muted">В классе пока нет учеников.</p>
            ) : (
              <ol className="students">
                {students.map((s) => (
                  <li key={s.id}>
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
                      <span className="student-name" onDoubleClick={() => setEditing(s.id)}>
                        {s.name}
                      </span>
                    )}
                    <span className="student-tools">
                      <button className="icon-btn" title="Исправить" onClick={() => setEditing(s.id)}>
                        ✎
                      </button>
                      <button className="icon-btn" title="Удалить из класса" onClick={() => removeStudent(s)}>
                        ✕
                      </button>
                    </span>
                  </li>
                ))}
              </ol>
            )}
          </>
        )}
      </main>

      {pasteOpen && selected && (
        <PasteRoster
          className={selected.name}
          onClose={() => setPasteOpen(false)}
          onAdd={async (names) => {
            setPasteOpen(false);
            await addNames(names);
          }}
        />
      )}
      {dialog}
    </div>
  );
}

/** Окно вставки списка учеников с предпросмотром. */
function PasteRoster({
  className,
  onAdd,
  onClose,
}: {
  className: string;
  onAdd: (names: string[]) => void;
  onClose: () => void;
}) {
  const [text, setText] = useState("");
  const names = useMemo(() => parseRoster(text), [text]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  return (
    <div className="modal-backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="modal roster" role="dialog" aria-label="Вставить список учеников">
        <h3>Список учеников — {className}</h3>
        <p className="muted roster-help">
          Вставьте список: по одному ученику в строке. Подойдёт копия из Word, таблица из Excel или электронного
          журнала — номера и заголовки уберутся сами. Кто уже есть в классе, повторно не добавится.
        </p>
        <div className="roster-body">
          <textarea
            autoFocus
            value={text}
            onChange={(e) => setText(e.target.value)}
            placeholder={"Иванов Иван\nПетрова Анна\n…"}
            spellCheck={false}
          />
          <ol className="roster-preview">
            {names.map((n, i) => (
              <li key={i}>{n}</li>
            ))}
          </ol>
        </div>
        <div className="modal-actions">
          <button onClick={onClose}>Отмена</button>
          <button className="primary" disabled={!names.length} onClick={() => onAdd(names)}>
            Добавить {names.length ? `учеников: ${names.length}` : ""}
          </button>
        </div>
      </div>
    </div>
  );
}
