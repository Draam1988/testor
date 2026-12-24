import { useEffect, useState } from "react";
import { QUESTION_TYPES, type AnswerOption, type Asset, type Question, type QuestionHistory, type QuestionType } from "@testor/shared";
import { changeType, move, newOption, questionIssues, toggleCorrect } from "../model";
import { useDragReorder } from "../useDragReorder";
import { historyHint, historyPercent } from "../text";
import { Icon } from "./Icon";
import { ImageSlot } from "./ImageSlot";
import { MathTextInput } from "./MathTextInput";
import { ClozeEditor } from "./ClozeEditor";
import { EssayEditor } from "./EssayEditor";
import { MatchingEditor } from "./MatchingEditor";
import { OrderingEditor } from "./OrderingEditor";
import { ShortAnswerEditor } from "./ShortAnswerEditor";

/**
 * Сжимает картинку и ставит её в вопрос. `attach` получает вопрос таким, какой он стал к концу сжатия:
 * набранное за это время не откатывается.
 */
export type AddImage = (file: File, attach: (q: Question, imageId: string) => Question) => void;

interface Props {
  question: Question;
  index: number;
  total: number;
  assets: Record<string, Asset>;
  onChange: (q: Question) => void;
  addImage: AddImage;
  onDuplicate: () => void;
  onDelete: () => void;
  /** Поставить курсор в текст вопроса (для только что добавленного вопроса). */
  autoFocus?: boolean;
  /** Как этот вопрос решали в прошлых работах. */
  hint?: QuestionHistory;
}

export function QuestionEditor({ question: q, index, total, assets, onChange, addImage, onDuplicate, onDelete, autoFocus, hint }: Props) {
  const [focusOption, setFocusOption] = useState<string | null>(null);
  const issues = questionIssues(q);
  // «Верно / неверно»: тексты вариантов фиксированы, учитель лишь отмечает верный.
  const fixed = q.type === "truefalse";

  // Фокус на поле нового варианта после добавления (Enter) или удаления (Backspace).
  useEffect(() => {
    if (!focusOption) return;
    document.querySelector<HTMLElement>(`[data-option="${focusOption}"]`)?.focus();
    setFocusOption(null);
  }, [focusOption]);

  const setOptions = (options: AnswerOption[]) => onChange({ ...q, options });
  const drag = useDragReorder((from, to) => setOptions(move(q.options, from, to)));
  const patchOption = (id: string, patch: Partial<AnswerOption>) =>
    setOptions(q.options.map((o) => (o.id === id ? { ...o, ...patch } : o)));

  const addOptionAfter = (i: number) => {
    const opt = newOption();
    const options = q.options.slice();
    options.splice(i + 1, 0, opt);
    setOptions(options);
    setFocusOption(opt.id);
  };

  const removeOption = (i: number) => {
    const prev = q.options[i - 1] ?? q.options[i + 1];
    setOptions(q.options.filter((_, j) => j !== i));
    if (prev) setFocusOption(prev.id);
  };

  const pickOptionImage = (file: File, id: string) =>
    addImage(file, (now, imageId) => ({ ...now, options: now.options.map((o) => (o.id === id ? { ...o, imageId } : o)) }));
  const pickQuestionImage = (file: File) => addImage(file, (now, imageId) => ({ ...now, imageId }));

  const choiceBody = () => (
    <>
      <div className="options-title">
        <span className="kicker">Варианты ответа</span>
        <span className="hint">{q.type === "truefalse" ? "отметьте верное" : `отметьте ${q.type !== "multiple" ? "правильный" : "все правильные"}`}</span>
      </div>

      <div className="options">
        {q.options.map((o, i) => (
          <div key={o.id} className={`option ${drag.rowClass(i)}`} {...drag.rowProps(i)}>
            {!fixed && (
              <span className="drag-handle" title="Перетащить" {...drag.handleProps(i)}>
                <Icon name="grip" size={14} />
              </span>
            )}
            <button
              className={`${q.type !== "multiple" ? "correct-mark radio" : "correct-mark"}${o.correct ? " on" : ""}`}
              role={q.type !== "multiple" ? "radio" : "checkbox"}
              aria-checked={o.correct}
              onClick={() => onChange(toggleCorrect(q, o.id))}
              title="Правильный ответ"
            >
              {o.correct && (q.type !== "multiple" ? <span className="dot" /> : <Icon name="check" size={12} stroke={2.2} />)}
            </button>
            <div className="option-body">
              {fixed ? (
                <span className="option-text">{o.text}</span>
              ) : (
                <MathTextInput
                  className="option-text"
                  dataAttr={{ "data-option": o.id }}
                  placeholder={`Ответ ${i + 1}`}
                  value={o.text}
                  onChange={(text) => patchOption(o.id, { text })}
                  onPasteImage={(file) => pickOptionImage(file, o.id)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") {
                      e.preventDefault();
                      const next = q.options[i + 1];
                      if (next) setFocusOption(next.id);
                      else addOptionAfter(i);
                    } else if (e.key === "Backspace" && !o.text && !o.imageId && q.options.length > 1) {
                      e.preventDefault();
                      removeOption(i);
                    }
                  }}
                />
              )}
              {!fixed && o.imageId && (
                <ImageSlot
                  compact
                  asset={assets[o.imageId]}
                  onPick={(file) => pickOptionImage(file, o.id)}
                  onRemove={() => patchOption(o.id, { imageId: null })}
                />
              )}
            </div>
            <span className="option-note">{o.correct ? "верный" : ""}</span>
            {!fixed && (
            <div className="option-tools">
              {!o.imageId && (
                <ImageSlot
                  compact
                  asset={undefined}
                  onPick={(file) => pickOptionImage(file, o.id)}
                  onRemove={() => {}}
                />
              )}
              <button className="btn btn-icon" title="Выше" disabled={i === 0} onClick={() => setOptions(move(q.options, i, i - 1))}>
                <Icon name="up" />
              </button>
              <button
                className="btn btn-icon"
                title="Ниже"
                disabled={i === q.options.length - 1}
                onClick={() => setOptions(move(q.options, i, i + 1))}
              >
                <Icon name="dn" />
              </button>
              <button className="btn btn-icon" title="Удалить вариант" onClick={() => removeOption(i)}>
                <Icon name="x" />
              </button>
            </div>
            )}
          </div>
        ))}
      </div>
      {!fixed && (
      <div className="options-foot">
        <button className="btn btn-ghost" onClick={() => addOptionAfter(q.options.length - 1)}>
          <Icon name="plus" /> Ответ
        </button>
        <span className="small muted">
          <kbd>Enter</kbd> — следующий вариант · <kbd>Backspace</kbd> в пустом — удалить · картинку можно вставить из буфера · <kbd>Alt</kbd>+<kbd>=</kbd> — формула
        </span>
      </div>
      )}
    </>
  );

  return (
    <div className="qedit">
      <div className="qedit-head">
        <h2>
          Вопрос {index + 1} <span className="of">из {total}</span>
        </h2>
        <div className="qedit-actions">
          <button className="btn btn-ghost ink" onClick={onDuplicate} title="Создать копию вопроса">
            <Icon name="copy" /> Дублировать
          </button>
          <button className="btn btn-ghost danger" onClick={onDelete}>
            <Icon name="trash" /> Удалить
          </button>
        </div>
      </div>

      {hint && (
        <div className="q-hint small muted">
          {historyHint(hint)}
          {hint.changed && " · вопрос изменён после последней работы"}
          {hint.answered >= 5 && historyPercent(hint) !== null && historyPercent(hint)! < 30 && (
            <span className="warn-text"> · {hint.avgShare != null ? "Мало баллов: возможно, задание непонятно" : "Мало кто решает: проверьте правильный ответ"}</span>
          )}
        </div>
      )}

      <div className="qedit-row">
        <label className="meta-field">
          <span className="label">Тип</span>
          <select className="select" value={q.type} onChange={(e) => onChange(changeType(q, e.target.value as QuestionType))}>
            {QUESTION_TYPES.map(({ type, label }) => (
              <option key={type} value={type}>
                {label}
              </option>
            ))}
          </select>
        </label>
        <label className="meta-field">
          <span className="label">Баллы</span>
          <input
            className="input short num"
            type="number"
            min={0.5}
            step={0.5}
            value={Number.isFinite(q.points) ? q.points : ""}
            onChange={(e) => onChange({ ...q, points: e.target.valueAsNumber })}
          />
        </label>
      </div>

      {q.type !== "cloze" && (
      <div className="qtext-row">
        <MathTextInput
          multiline
          className="input qtext-input"
          placeholder="Текст вопроса"
          value={q.text}
          autoFocus={autoFocus}
          onChange={(text) => onChange({ ...q, text })}
          onPasteImage={pickQuestionImage}
        >
          <button className="btn btn-ghost sigma" title="Вставить формулу (Alt+=)">
            ∑
          </button>
        </MathTextInput>
      </div>
      )}

      <ImageSlot
        asset={q.imageId ? assets[q.imageId] : undefined}
        onPick={pickQuestionImage}
        onRemove={() => onChange({ ...q, imageId: null })}
      />

      {q.type === "short" ? (
        <ShortAnswerEditor question={q} onChange={onChange} />
      ) : q.type === "matching" ? (
        <MatchingEditor question={q} assets={assets} onChange={onChange} addImage={addImage} />
      ) : q.type === "essay" ? (
        <EssayEditor question={q} onChange={onChange} />
      ) : q.type === "cloze" ? (
        <ClozeEditor question={q} onChange={onChange} />
      ) : q.type === "ordering" ? (
        <OrderingEditor question={q} assets={assets} onChange={onChange} addImage={addImage} />
      ) : (
        choiceBody()
      )}

      {issues.length > 0 && (
        <div className="q-issues">
          <Icon name="alert" size={14} /> {issues.join(" · ")}
        </div>
      )}
    </div>
  );
}
