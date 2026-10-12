import { useState } from "react";
import type { Question } from "@testor/shared";
import { questionIssues } from "../model";
import { Icon } from "./Icon";
import { mathToPlain } from "@testor/shared";

interface Props {
  questions: Question[];
  selectedId: string;
  onSelect: (id: string) => void;
  onReorder: (from: number, to: number) => void;
  onAdd: () => void;
  onQuickInput: () => void;
}

/** Список вопросов слева. Порядок меняется перетаскиванием. */
export function QuestionList({ questions, selectedId, onSelect, onReorder, onAdd, onQuickInput }: Props) {
  const [dragFrom, setDragFrom] = useState<number | null>(null);
  const [dragOver, setDragOver] = useState<number | null>(null);

  const endDrag = () => {
    setDragFrom(null);
    setDragOver(null);
  };

  return (
    <aside className="qlist">
      <div className="kicker qlist-head">Вопросы · {questions.length}</div>
      <ol>
        {questions.map((q, i) => {
          const issues = questionIssues(q);
          const cls = [
            q.id === selectedId && "selected",
            dragFrom === i && "dragging",
            dragOver === i && dragFrom !== null && dragFrom !== i && (dragFrom < i ? "drop-after" : "drop-before"),
          ]
            .filter(Boolean)
            .join(" ");
          return (
            <li
              key={q.id}
              className={cls}
              draggable
              onClick={() => onSelect(q.id)}
              onDragStart={(e) => {
                e.dataTransfer.effectAllowed = "move";
                e.dataTransfer.setData("text/plain", String(i));
                setDragFrom(i);
              }}
              onDragOver={(e) => {
                if (dragFrom === null) return;
                e.preventDefault();
                setDragOver(i);
              }}
              onDrop={(e) => {
                e.preventDefault();
                if (dragFrom !== null) onReorder(dragFrom, i);
                endDrag();
              }}
              onDragEnd={endDrag}
            >
              <span className="qnum">{i + 1}</span>
              <span className="qtext">{mathToPlain(q.text).trim() || (q.imageId ? "Вопрос-картинка" : "Новый вопрос")}</span>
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
