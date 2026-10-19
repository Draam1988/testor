import { useState } from "react";
import type { Variant } from "@testor/shared";
import { Icon } from "./Icon";

interface Props {
  variants: Variant[];
  activeId: string | null;
  onSelect: (id: string) => void;
  onAdd: () => void;
  /** Копия текущего варианта со всеми вопросами. */
  onDuplicate: () => void;
  onRename: (id: string, name: string) => void;
  onDelete: (id: string) => void;
}

/** Полоса вариантов теста: вкладки, «+ Вариант», «Дублировать вариант». */
export function VariantBar({ variants, activeId, onSelect, onAdd, onDuplicate, onRename, onDelete }: Props) {
  const [renaming, setRenaming] = useState<string | null>(null);
  const several = variants.length >= 2;

  return (
    <div className="variant-bar">
      <span className="kicker">Варианты теста</span>
      {several &&
        variants.map((v) =>
          renaming === v.id ? (
            <input
              key={v.id}
              className="variant-rename"
              autoFocus
              defaultValue={v.name}
              onBlur={(e) => {
                const name = e.target.value.trim();
                if (name && name !== v.name) onRename(v.id, name);
                setRenaming(null);
              }}
              onKeyDown={(e) => {
                if (e.key === "Enter") (e.target as HTMLInputElement).blur();
                if (e.key === "Escape") setRenaming(null);
              }}
            />
          ) : (
            <button
              key={v.id}
              className={v.id === activeId ? "variant-tab on" : "variant-tab"}
              onClick={() => onSelect(v.id)}
              onDoubleClick={() => setRenaming(v.id)}
              title="Двойной щелчок — переименовать"
            >
              {v.name}
            </button>
          ),
        )}
      {!several && <span className="small muted">один вариант</span>}
      <span className="variant-actions">
        <button className="btn btn-ghost" onClick={onAdd} title="Новый вариант с пустым вопросом">
          <Icon name="plus" /> Вариант теста
        </button>
        <button className="btn btn-ghost" onClick={onDuplicate} title="Копия варианта со всеми вопросами — чтобы не писать с нуля">
          <Icon name="copy" /> Дублировать вариант
        </button>
        {several && activeId && (
          <button className="btn btn-ghost danger" onClick={() => onDelete(activeId)} title="Удалить выбранный вариант">
            <Icon name="trash" /> Удалить вариант
          </button>
        )}
      </span>
    </div>
  );
}
