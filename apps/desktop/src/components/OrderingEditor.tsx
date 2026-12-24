import { useEffect, useState } from "react";
import { orderingData, type Asset, type OrderingData, type PartItem, type Question } from "@testor/shared";
import { move, newPartItem } from "../model";
import { useDragReorder } from "../useDragReorder";
import { Icon } from "./Icon";
import { ImageSlot } from "./ImageSlot";
import { MathTextInput } from "./MathTextInput";
import type { AddImage } from "./QuestionEditor";

interface Props {
  question: Question;
  assets: Record<string, Asset>;
  onChange: (q: Question) => void;
  addImage: AddImage;
}

/** «Порядок»: элементы в правильном порядке; ученик получит их перемешанными. */
export function OrderingEditor({ question: q, assets, onChange, addImage }: Props) {
  const { items } = orderingData(q);
  const [focus, setFocus] = useState<string | null>(null);
  const drag = useDragReorder((from, to) => set(move(items, from, to)));
  const set = (next: PartItem[]) => onChange({ ...q, data: { items: next } satisfies OrderingData as unknown as Record<string, unknown> });

  useEffect(() => {
    if (!focus) return;
    document.querySelector<HTMLElement>(`[data-part="${focus}"]`)?.focus();
    setFocus(null);
  }, [focus]);

  const patch = (id: string, p: Partial<PartItem>) => set(items.map((x) => (x.id === id ? { ...x, ...p } : x)));
  const pick = (file: File, id: string) =>
    addImage(file, (now, imageId) => {
      if (now.type !== "ordering") return now;
      const data: OrderingData = { items: orderingData(now).items.map((x) => (x.id === id ? { ...x, imageId } : x)) };
      return { ...now, data: data as unknown as Record<string, unknown> };
    });
  const addAfter = (i: number) => {
    const x = newPartItem();
    const next = items.slice();
    next.splice(i + 1, 0, x);
    set(next);
    setFocus(x.id);
  };
  const remove = (i: number) => {
    const prev = items[i - 1] ?? items[i + 1];
    set(items.filter((_, j) => j !== i));
    if (prev) setFocus(prev.id);
  };

  return (
    <div className="ordering-edit">
      <div className="options-title">
        <span className="kicker">Элементы — в правильном порядке</span>
        <span className="hint">ученик получит их перемешанными</span>
      </div>
      <div className="options">
        {items.map((x, i) => (
          <div key={x.id} className={`option ${drag.rowClass(i)}`} {...drag.rowProps(i)}>
            <span className="pair-num drag-handle" title="Перетащить" {...drag.handleProps(i)}>
              {i + 1}.
            </span>
            <div className="option-body">
              <MathTextInput
                className="option-text"
                dataAttr={{ "data-part": x.id }}
                placeholder={`Элемент ${i + 1}`}
                value={x.text}
                onChange={(text) => patch(x.id, { text })}
                onPasteImage={(file) => pick(file, x.id)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") {
                    const next = items[i + 1];
                    if (next) setFocus(next.id);
                    else addAfter(i);
                  } else if (e.key === "Backspace" && !x.text && !x.imageId && items.length > 1) {
                    e.preventDefault();
                    remove(i);
                  }
                }}
              />
              {x.imageId && (
                <ImageSlot compact asset={assets[x.imageId]} onPick={(file) => pick(file, x.id)} onRemove={() => patch(x.id, { imageId: null })} />
              )}
            </div>
            <div className="option-tools">
              {!x.imageId && <ImageSlot compact asset={undefined} onPick={(file) => pick(file, x.id)} onRemove={() => {}} />}
              <button className="btn btn-icon" title="Выше" disabled={i === 0} onClick={() => set(move(items, i, i - 1))}>
                <Icon name="up" />
              </button>
              <button className="btn btn-icon" title="Ниже" disabled={i === items.length - 1} onClick={() => set(move(items, i, i + 1))}>
                <Icon name="dn" />
              </button>
              <button className="btn btn-icon" title="Удалить элемент" onClick={() => remove(i)}>
                <Icon name="x" />
              </button>
            </div>
          </div>
        ))}
      </div>
      <div className="options-foot">
        <button className="btn btn-ghost" onClick={() => addAfter(items.length - 1)}>
          <Icon name="plus" /> Элемент
        </button>
      </div>
    </div>
  );
}
