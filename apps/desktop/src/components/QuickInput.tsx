import { useEffect, useMemo, useState } from "react";
import type { Question } from "@testor/shared";
import { parseQuickInput } from "../quickInput";

interface Props {
  onAdd: (questions: Question[]) => void;
  onClose: () => void;
}

const EXAMPLE = `1. Чему равно 1/2 + 1/4?
*3/4
2/6
1/6

2. Какие дроби равны 1/2? (2 балла)
а) 2/4
б) 3/5
в) 5/10
Ответ: а, в`;

/** Окно быстрого ввода: вставить вопросы обычным текстом и сразу увидеть результат разбора. */
export function QuickInput({ onAdd, onClose }: Props) {
  const [text, setText] = useState("");
  const parsed = useMemo(() => parseQuickInput(text), [text]);
  const warningCount = parsed.filter((p) => p.warnings.length).length;

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  return (
    <div className="modal-backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="modal quick" role="dialog" aria-label="Быстрый ввод">
        <div className="quick-head">
          <h3>Быстрый ввод вопросов</h3>
          <button className="ghost" onClick={() => setText(EXAMPLE)} title="Вставить пример">
            Показать пример
          </button>
        </div>
        <div className="quick-body">
          <div className="quick-left">
            <textarea
              autoFocus
              value={text}
              onChange={(e) => setText(e.target.value)}
              placeholder="Вставьте или наберите вопросы…"
              spellCheck={false}
            />
            <div className="quick-help muted">
              <b>Вопросы</b> разделяйте пустой строкой. Номер «1.» необязателен.
              <br />
              <b>Правильный ответ</b> — <code>*</code> или <code>+</code> в начале варианта, либо строка{" "}
              <code>Ответ: а, в</code>.
              <br />
              <b>Варианты</b> можно помечать <code>а)</code> <code>a.</code> <code>1)</code> <code>-</code>.{" "}
              <b>Баллы</b> — <code>(2 балла)</code> в конце вопроса.
              <br />
              Несколько правильных — вопрос станет «несколько ответов».
            </div>
          </div>
          <div className="quick-right">
            {parsed.length === 0 ? (
              <p className="muted quick-empty">Здесь появятся распознанные вопросы.</p>
            ) : (
              <ol className="quick-list">
                {parsed.map(({ question: q, warnings }) => (
                  <li key={q.id} className={warnings.length ? "warn" : ""}>
                    <div className="quick-q">
                      {q.text || <span className="muted">— без текста —</span>}
                      <span className="quick-meta muted">
                        {q.type === "multiple" ? "несколько ответов" : "один ответ"} · {q.points} балл.
                      </span>
                    </div>
                    <ul>
                      {q.options.map((o) => (
                        <li key={o.id} className={o.correct ? "correct" : ""}>
                          {o.correct ? "✓ " : "○ "}
                          {o.text}
                        </li>
                      ))}
                    </ul>
                    {warnings.map((w) => (
                      <div key={w} className="quick-warning">
                        {w}
                      </div>
                    ))}
                  </li>
                ))}
              </ol>
            )}
          </div>
        </div>
        <div className="modal-actions">
          {warningCount > 0 && (
            <span className="muted quick-note">
              С замечаниями: {warningCount} — их можно поправить после добавления
            </span>
          )}
          <button onClick={onClose}>Отмена</button>
          <button
            className="primary"
            disabled={parsed.length === 0}
            onClick={() => onAdd(parsed.map((p) => p.question))}
          >
            Добавить {parsed.length ? `вопросов: ${parsed.length}` : ""}
          </button>
        </div>
      </div>
    </div>
  );
}
