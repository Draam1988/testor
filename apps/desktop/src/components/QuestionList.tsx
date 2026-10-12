import { useState } from "react";
import type { Question } from "@testor/shared";
import { questionIssues } from "../model";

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
      <div className="qlist-head">Вопросы: {questions.length}</div>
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
              <span className="qtext">{q.text.trim() || (q.imageId ? "🖼 Картинка" : "Новый вопрос")}</span>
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
        <button className="qlist-add" onClick={onAdd}>
          + Вопрос
        </button>
        <button className="qlist-quick" onClick={onQuickInput} title="Вставить сразу несколько вопросов текстом">
          Вставить текстом
        </button>
      </div>
    </aside>
  );
}
