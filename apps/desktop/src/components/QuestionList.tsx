import type { Question, QuestionHistory } from "@testor/shared";
import { historyHint, historyPercent } from "../text";
import { questionIssues } from "../model";
import { useDragReorder } from "../useDragReorder";
import { Icon } from "./Icon";
import { mathToPlain } from "@testor/shared";

interface Props {
  questions: Question[];
  selectedId: string;
  onSelect: (id: string) => void;
  onReorder: (from: number, to: number) => void;
  onAdd: () => void;
  onQuickInput: () => void;
  /** Подсказки из журнала по id вопроса. */
  hints?: Record<string, QuestionHistory>;
}

/** Список вопросов слева. Порядок меняется перетаскиванием. */
export function QuestionList({ questions, selectedId, onSelect, onReorder, onAdd, onQuickInput, hints }: Props) {
  const drag = useDragReorder(onReorder);

  return (
    <aside className="qlist">
      <div className="kicker qlist-head">Вопросы · {questions.length}</div>
      <ol>
        {questions.map((q, i) => {
          const issues = questionIssues(q);
          const cls = [q.id === selectedId && "selected", drag.rowClass(i)].filter(Boolean).join(" ");
          return (
            <li
              key={q.id}
              className={cls}
              onClick={() => onSelect(q.id)}
              {...drag.handleProps(i)}
              {...drag.rowProps(i)}
            >
              <span className="qnum">{i + 1}</span>
              <span className="qtext">{mathToPlain(q.text).trim() || (q.imageId ? "Вопрос-картинка" : "Новый вопрос")}</span>
              {hints?.[q.id] && historyPercent(hints[q.id]) !== null && (
                <span
                  className={`qhint ${historyPercent(hints[q.id])! < 30 ? "bad-text" : historyPercent(hints[q.id])! < 70 ? "warn-text" : "muted"}`}
                  title={historyHint(hints[q.id])}
                >
                  {historyPercent(hints[q.id])}%
                </span>
              )}
              {issues.length > 0 && (
                <span className="qwarn" title={issues.join("\n")}>
                  !
                </span>
              )}
            </li>
          );
        })}
      </ol>
      <div className="qlist-foot">
        <button className="btn btn-secondary btn-tall qlist-add" onClick={onAdd}>
          <Icon name="plus" /> Вопрос
        </button>
        <button className="btn btn-ghost" onClick={onQuickInput} title="Вставить сразу несколько вопросов текстом">
          Вставить текстом
        </button>
      </div>
    </aside>
  );
}
