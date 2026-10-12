import { useState } from "react";

/**
 * Перетаскивание строк списка (HTML5 drag-and-drop).
 * `handleProps(i)` — для «ручки» (draggable), `rowProps(i)` — для строки (приём),
 * `rowClass(i)` — подсветка места вставки. У строк с полями ввода тянут за ручку,
 * иначе нельзя выделять текст мышью; в списке без полей оба набора ставят на строку.
 */
export function useDragReorder(onReorder: (from: number, to: number) => void) {
  const [from, setFrom] = useState<number | null>(null);
  const [over, setOver] = useState<number | null>(null);
  const end = () => {
    setFrom(null);
    setOver(null);
  };
  const handleProps = (i: number) => ({
    draggable: true,
    onDragStart: (e: React.DragEvent) => {
      e.dataTransfer.effectAllowed = "move";
      e.dataTransfer.setData("text/plain", String(i));
      setFrom(i);
    },
    onDragEnd: end,
  });
  const rowProps = (i: number) => ({
    onDragOver: (e: React.DragEvent) => {
      if (from === null) return;
      e.preventDefault();
      setOver(i);
    },
    onDrop: (e: React.DragEvent) => {
      e.preventDefault();
      if (from !== null && from !== i) onReorder(from, i);
      end();
    },
  });
  const rowClass = (i: number) =>
    [from === i && "dragging", over === i && from !== null && from !== i && (from < i ? "drop-after" : "drop-before")]
      .filter(Boolean)
      .join(" ");
  return { handleProps, rowProps, rowClass };
}
