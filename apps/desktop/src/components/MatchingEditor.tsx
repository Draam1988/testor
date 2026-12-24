import { useEffect, useState } from "react";
import { matchingData, type Asset, type MatchingData, type MatchingPair, type PartItem, type Question } from "@testor/shared";
import { move, newPair, newPartItem } from "../model";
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

/** «Соответствие»: пары «слева — справа» и лишние варианты справа. */
export function MatchingEditor({ question: q, assets, onChange, addImage }: Props) {
  const d = matchingData(q);
  const [focus, setFocus] = useState<string | null>(null);
  const dragPairs = useDragReorder((from, to) => set({ pairs: move(d.pairs, from, to) }));
  const dragExtras = useDragReorder((from, to) => set({ extras: move(d.extras, from, to) }));
  const set = (patch: Partial<MatchingData>) => onChange({ ...q, data: { ...d, ...patch } as unknown as Record<string, unknown> });

  useEffect(() => {
    if (!focus) return;
    document.querySelector<HTMLElement>(`[data-part="${focus}"]`)?.focus();
    setFocus(null);
  }, [focus]);

  const patchPair = (id: string, patch: Partial<MatchingPair>) =>
    set({ pairs: d.pairs.map((p) => (p.id === id ? { ...p, ...patch } : p)) });
  const patchExtra = (id: string, patch: Partial<PartItem>) =>
    set({ extras: d.extras.map((x) => (x.id === id ? { ...x, ...patch } : x)) });
  const pick = (file: File, attach: (d: MatchingData, imageId: string) => Partial<MatchingData>) =>
    addImage(file, (now, imageId) => {
      if (now.type !== "matching") return now;
      const data = matchingData(now);
      return { ...now, data: { ...data, ...attach(data, imageId) } as unknown as Record<string, unknown> };
    });
  const pickPair = (file: File, id: string, field: "leftImageId" | "rightImageId") =>
    pick(file, (now, imageId) => ({ pairs: now.pairs.map((p) => (p.id === id ? { ...p, [field]: imageId } : p)) }));
  const pickExtra = (file: File, id: string) =>
    pick(file, (now, imageId) => ({ extras: now.extras.map((x) => (x.id === id ? { ...x, imageId } : x)) }));
  const removePair = (i: number) => {
    const prev = d.pairs[i - 1] ?? d.pairs[i + 1];
    set({ pairs: d.pairs.filter((_, j) => j !== i) });
    if (prev) setFocus(`${prev.id}-l`);
  };
  const addPairAfter = (i: number) => {
    const p = newPair();
    const pairs = d.pairs.slice();
    pairs.splice(i + 1, 0, p);
    set({ pairs });
    setFocus(`${p.id}-l`);
  };

  const side = (
    value: string,
    imageId: string | null,
    part: string,
    placeholder: string,
    onText: (t: string) => void,
    onFile: (file: File) => void,
    onRemoveImage: () => void,
    onKeyDown?: (e: React.KeyboardEvent) => void,
  ) => (
    <div className="pair-side">
      <MathTextInput
        className="option-text"
        dataAttr={{ "data-part": part }}
        placeholder={placeholder}
        value={value}
        onChange={onText}
        onKeyDown={onKeyDown}
        onPasteImage={onFile}
      />
      {imageId && (
        <ImageSlot compact asset={assets[imageId]} onPick={onFile} onRemove={onRemoveImage} />
      )}
    </div>
  );

  return (
    <div className="matching-edit">
      <div className="options-title">
        <span className="kicker">Пары</span>
        <span className="hint">слева — что сопоставить, справа — ответ</span>
      </div>
      <div className="options">
        {d.pairs.map((p, i) => (
          <div key={p.id} className={`option pair-row ${dragPairs.rowClass(i)}`} {...dragPairs.rowProps(i)}>
            <span className="pair-num drag-handle" title="Перетащить" {...dragPairs.handleProps(i)}>
              {i + 1}
            </span>
            {side(p.left, p.leftImageId, `${p.id}-l`, "Слева", (left) => patchPair(p.id, { left }), (file) => pickPair(file, p.id, "leftImageId"), () => patchPair(p.id, { leftImageId: null }), (e) => {
              if (e.key === "Backspace" && !p.left && !p.leftImageId && !p.right && !p.rightImageId && d.pairs.length > 1) {
                e.preventDefault();
                removePair(i);
              } else if (e.key === "Enter") setFocus(`${p.id}-r`);
            })}
            <span className="pair-arrow">→</span>
            {side(p.right, p.rightImageId, `${p.id}-r`, "Справа", (right) => patchPair(p.id, { right }), (file) => pickPair(file, p.id, "rightImageId"), () => patchPair(p.id, { rightImageId: null }), (e) => {
              if (e.key === "Enter") {
                const next = d.pairs[i + 1];
                if (next) setFocus(`${next.id}-l`);
                else addPairAfter(i);
              }
            })}
            <div className="option-tools">
              {!p.leftImageId && (
                <ImageSlot compact asset={undefined} onPick={(file) => pickPair(file, p.id, "leftImageId")} onRemove={() => {}} />
              )}
              <button className="btn btn-icon" title="Выше" disabled={i === 0} onClick={() => set({ pairs: move(d.pairs, i, i - 1) })}>
                <Icon name="up" />
              </button>
              <button className="btn btn-icon" title="Ниже" disabled={i === d.pairs.length - 1} onClick={() => set({ pairs: move(d.pairs, i, i + 1) })}>
                <Icon name="dn" />
              </button>
              <button className="btn btn-icon" title="Удалить пару" onClick={() => removePair(i)}>
                <Icon name="x" />
              </button>
            </div>
          </div>
        ))}
      </div>
      <div className="options-foot">
        <button className="btn btn-ghost" onClick={() => addPairAfter(d.pairs.length - 1)}>
          <Icon name="plus" /> Пара
        </button>
      </div>

      <div className="options-title">
        <span className="kicker">Лишние варианты справа</span>
        <span className="hint">чтобы последнюю пару нельзя было угадать</span>
      </div>
      {d.extras.map((x, xi) => (
        <div key={x.id} className={`option ${dragExtras.rowClass(xi)}`} {...dragExtras.rowProps(xi)}>
          <span className="drag-handle" title="Перетащить" {...dragExtras.handleProps(xi)}>
            <Icon name="grip" size={14} />
          </span>
          <div className="option-body">
            <MathTextInput
              className="option-text"
              dataAttr={{ "data-part": x.id }}
              placeholder="Лишний вариант"
              value={x.text}
              onChange={(text) => patchExtra(x.id, { text })}
              onPasteImage={(file) => pickExtra(file, x.id)}
            />
            {x.imageId && (
              <ImageSlot compact asset={assets[x.imageId]} onPick={(file) => pickExtra(file, x.id)} onRemove={() => patchExtra(x.id, { imageId: null })} />
            )}
          </div>
          <div className="option-tools">
            {!x.imageId && <ImageSlot compact asset={undefined} onPick={(file) => pickExtra(file, x.id)} onRemove={() => {}} />}
            <button className="btn btn-icon" title="Удалить" onClick={() => set({ extras: d.extras.filter((e) => e.id !== x.id) })}>
              <Icon name="x" />
            </button>
          </div>
        </div>
      ))}
      <div className="options-foot">
        <button
          className="btn btn-ghost"
          onClick={() => {
            const x = newPartItem();
            set({ extras: [...d.extras, x] });
            setFocus(x.id);
          }}
        >
          <Icon name="plus" /> Лишний вариант
        </button>
      </div>
    </div>
  );
}
