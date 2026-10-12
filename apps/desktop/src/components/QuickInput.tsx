import { useEffect, useMemo, useState } from "react";
import { clozeData, matchingData, shortData, type Question } from "@testor/shared";
import { parseQuickInput } from "../quickInput";
import { count, POINTS, QUESTIONS } from "../text";
import { Icon } from "./Icon";
import { MathText } from "./MathText";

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
Ответ: а, в

3. Сколько будет 1/4 + 1/4?
Ответ: 0,5; 1/2

4. 1/2 больше 1/3
*Верно
Неверно

5. Сопоставьте столицы
Франция = Париж
Италия = Рим
= Лондон

6. Столица Франции — [[Париж|Paris]], а 2 + 2 = [[*4|5|22]].`;

const TYPE_HINT: Record<Question["type"], string> = {
  single: "один ответ",
  multiple: "несколько",
  truefalse: "верно / неверно",
  short: "краткий ответ",
  matching: "соответствие",
  ordering: "порядок",
  cloze: "пропуски",
  essay: "развёрнутый ответ",
};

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
    <div className="backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="sheet quick" role="dialog" aria-label="Быстрый ввод">
        <div className="sheet-head">
          <div className="title-block" style={{ display: "flex", flexDirection: "column", gap: 4 }}>
            <div className="kicker">Вставить текстом</div>
            <h2>Быстрый ввод вопросов</h2>
          </div>
          <button className="btn btn-ghost" onClick={() => setText(EXAMPLE)} title="Вставить пример">
            Показать пример
          </button>
        </div>
        <div className="quick-cols">
          <div className="quick-left">
            <textarea
              className="input quick-text"
              autoFocus
              value={text}
              onChange={(e) => setText(e.target.value)}
              placeholder="Вставьте или наберите вопросы…"
              spellCheck={false}
            />
            <div className="quick-help">
              <b>Вопросы</b> — через пустую строку, номер необязателен. <b>Верный ответ</b> — <code>*</code> или <code>+</code> в
              начале варианта либо строка <code>Ответ: а, в</code>. <b>Варианты</b> можно помечать <code>а)</code> <code>a.</code>{" "}
              <code>1)</code> <code>-</code>. <b>Баллы</b> — <code>(2 балла)</code> в конце вопроса. <b>Краткий ответ</b> — без вариантов,
              строка <code>Ответ: 0,5; 1/2</code>. <b>Соответствие</b> — строки <code>слева = справа</code>, лишний вариант <code>= текст</code>. <b>Пропуски</b> — <code>[[Париж|Paris]]</code>, с выбором <code>[[*4|5|22]]</code>. <b>Развёрнутый ответ</b> — без вариантов, строка <code>Ответ: развёрнутый</code>. <b>Формулы</b> — <code>{"$\\frac{1}{2}$"}</code>.
            </div>
          </div>
          <div className="quick-right">
            {parsed.length === 0 ? (
              <p className="empty-note">Здесь появятся распознанные вопросы.</p>
            ) : (
              parsed.map(({ question: q, warnings }, i) => (
                <div key={q.id} className="quick-q">
                  <div className="quick-q-head">
                    <span className="qnum">{i + 1}</span>
                    <span className="quick-q-text">{q.text ? <MathText text={q.text} /> : <span className="muted italic">без текста</span>}</span>
                    <span className="hint">
                      {TYPE_HINT[q.type]} · {count(q.points, POINTS)}
                    </span>
                  </div>
                  <div className="quick-opts">
                    {q.type === "short" &&
                      shortData(q).answers.map((a, k) => (
                        <span key={k} className="ok-text">
                          <Icon name="check" size={14} stroke={1.8} />
                          {a}
                        </span>
                      ))}
                    {q.type === "cloze" && (
                      <span className="muted">
                        {clozeData(q).gaps.length} {clozeData(q).gaps.length === 1 ? "пропуск" : "пропусков"}
                      </span>
                    )}
                    {q.type === "matching" &&
                      matchingData(q).pairs.map((p) => (
                        <span key={p.id} className="ok-text">
                          <Icon name="check" size={14} stroke={1.8} />
                          {p.left} → {p.right}
                        </span>
                      ))}
                    {q.options.map((o) => (
                      <span key={o.id} className={o.correct ? "ok-text" : ""}>
                        <Icon name={o.correct ? "check" : "dash"} size={14} stroke={o.correct ? 1.8 : 1.5} />
                        <MathText text={o.text} />
                      </span>
                    ))}
                  </div>
                  {warnings.map((w) => (
                    <div key={w} className="quick-warn">
                      <Icon name="alert" size={13} /> {w}
                    </div>
                  ))}
                </div>
              ))
            )}
          </div>
        </div>
        <div className="sheet-foot">
          {warningCount > 0 && <span className="note">С замечаниями: {warningCount} — их можно поправить после добавления</span>}
          <button className="btn btn-secondary btn-tall" onClick={onClose}>
            Отмена
          </button>
          <button className="btn btn-primary btn-tall" disabled={parsed.length === 0} onClick={() => onAdd(parsed.map((p) => p.question))}>
            {parsed.length ? `Добавить ${count(parsed.length, QUESTIONS)}` : "Добавить"}
          </button>
        </div>
      </div>
    </div>
  );
}
