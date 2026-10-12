import { useEffect, useState } from "react";
import { matchingData, type Asset, type MatchingData, type MatchingPair, type PartItem, type Question } from "@testor/shared";
import { move, newPair, newPartItem } from "../model";
import { useDragReorder } from "../useDragReorder";
import { Icon } from "./Icon";
import { ImageSlot } from "./ImageSlot";
import { MathTextInput } from "./MathTextInput";

interface Props {
  question: Question;
  assets: Record<string, Asset>;
  onChange: (q: Question) => void;
  addImage: (file: File) => Promise<string | null>;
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
  const pick = async (file: File, apply: (id: string) => void) => {
    const id = await addImage(file);
    if (id) apply(id);
  };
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
    onImage: (id: string | null) => void,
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
        onPasteImage={(file) => pick(file, (id) => onImage(id))}
      />
      {imageId && (
        <ImageSlot compact asset={assets[imageId]} onPick={(file) => pick(file, (id) => onImage(id))} onRemove={() => onImage(null)} />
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
            {side(p.left, p.leftImageId, `${p.id}-l`, "Слева", (left) => patchPair(p.id, { left }), (leftImageId) => patchPair(p.id, { leftImageId }), (e) => {
              if (e.key === "Backspace" && !p.left && !p.leftImageId && !p.right && !p.rightImageId && d.pairs.length > 1) {
                e.preventDefault();
                removePair(i);
              } else if (e.key === "Enter") setFocus(`${p.id}-r`);
            })}
            <span className="pair-arrow">→</span>
            {side(p.right, p.rightImageId, `${p.id}-r`, "Справа", (right) => patchPair(p.id, { right }), (rightImageId) => patchPair(p.id, { rightImageId }), (e) => {
              if (e.key === "Enter") {
                const next = d.pairs[i + 1];
                if (next) setFocus(`${next.id}-l`);
                else addPairAfter(i);
              }
            })}
            <div className="option-tools">
              {!p.leftImageId && (
                <ImageSlot compact asset={undefined} onPick={(file) => pick(file, (leftImageId) => patchPair(p.id, { leftImageId }))} onRemove={() => {}} />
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
              onPasteImage={(file) => pick(file, (imageId) => patchExtra(x.id, { imageId }))}
            />
            {x.imageId && (
              <ImageSlot compact asset={assets[x.imageId]} onPick={(file) => pick(file, (imageId) => patchExtra(x.id, { imageId }))} onRemove={() => patchExtra(x.id, { imageId: null })} />
            )}
          </div>
          <div className="option-tools">
            {!x.imageId && <ImageSlot compact asset={undefined} onPick={(file) => pick(file, (imageId) => patchExtra(x.id, { imageId }))} onRemove={() => {}} />}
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
