import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { ClozeGap } from "@testor/shared";
import { newPartItem } from "../model";
import { Icon } from "./Icon";

interface Props {
  gap: ClozeGap;
  anchor: DOMRect;
  onChange: (gap: ClozeGap) => void;
  /** Убрать пропуск, оставив в тексте верный ответ. */
  onRemove: () => void;
  onClose: () => void;
}

/** Настройки одного пропуска: ввод с верными записями или выбор из списка. */
export function GapPopover({ gap, anchor, onChange, onRemove, onClose }: Props) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState({ left: anchor.left, top: anchor.bottom + 6 });

  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const { width, height } = el.getBoundingClientRect();
    const left = Math.max(8, Math.min(anchor.left, window.innerWidth - width - 8));
    const below = anchor.bottom + 6;
    setPos({ left, top: below + height > window.innerHeight - 8 ? Math.max(8, anchor.top - height - 6) : below });
  }, [anchor]);

  useEffect(() => {
    const onDown = (e: MouseEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) onClose();
    };
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    document.addEventListener("mousedown", onDown, true);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDown, true);
      document.removeEventListener("keydown", onKey);
    };
  });

  const switchKind = (kind: "input" | "select") => {
    if (kind === gap.kind) return;
    if (kind === "select") {
      // Верные записи становятся вариантами; первый — верный.
      const options = gap.answers.filter((a) => a.trim()).map((text) => ({ ...newPartItem(), text }));
      while (options.length < 2) options.push(newPartItem());
      onChange({ ...gap, kind, options, correct: options[0].id });
    } else {
      const answers = gap.options.find((o) => o.id === gap.correct)?.text.trim() ? [gap.options.find((o) => o.id === gap.correct)!.text] : [""];
      onChange({ ...gap, kind, answers, options: [], correct: null });
    }
  };

  return (
    <div ref={ref} className="gap-pop" style={{ left: pos.left, top: pos.top }} role="dialog" aria-label="Пропуск">
      <div className="gap-kind" role="radiogroup" aria-label="Вид пропуска">
        <button className={`btn ${gap.kind === "input" ? "btn-secondary" : "btn-ghost"}`} role="radio" aria-checked={gap.kind === "input"} onClick={() => switchKind("input")}>
          Ввод
        </button>
        <button className={`btn ${gap.kind === "select" ? "btn-secondary" : "btn-ghost"}`} role="radio" aria-checked={gap.kind === "select"} onClick={() => switchKind("select")}>
          Выбор из списка
        </button>
      </div>

      {gap.kind === "input" ? (
        <>
          <span className="kicker">Верные ответы</span>
          {gap.answers.map((a, i) => (
            <div key={i} className="option">
              <input
                className="option-text"
                autoFocus={i === 0}
                placeholder={i === 0 ? "Например, Париж" : "Ещё одна запись"}
                value={a}
                onChange={(e) => onChange({ ...gap, answers: gap.answers.map((x, j) => (j === i ? e.target.value : x)) })}
              />
              {gap.answers.length > 1 && (
                <button className="btn btn-icon" title="Убрать" onClick={() => onChange({ ...gap, answers: gap.answers.filter((_, j) => j !== i) })}>
                  <Icon name="x" />
                </button>
              )}
            </div>
          ))}
          <button className="btn btn-ghost" onClick={() => onChange({ ...gap, answers: [...gap.answers, ""] })}>
            <Icon name="plus" /> Ещё запись
          </button>
        </>
      ) : (
        <>
          <span className="kicker">Варианты — отметьте верный</span>
          {gap.options.map((o, i) => (
            <div key={o.id} className="option">
              <button
                className={`correct-mark radio${o.id === gap.correct ? " on" : ""}`}
                role="radio"
                aria-checked={o.id === gap.correct}
                onClick={() => onChange({ ...gap, correct: o.id })}
                title="Верный вариант"
              >
                {o.id === gap.correct && <span className="dot" />}
              </button>
              <input
                className="option-text"
                placeholder={`Вариант ${i + 1}`}
                value={o.text}
                onChange={(e) => onChange({ ...gap, options: gap.options.map((x) => (x.id === o.id ? { ...x, text: e.target.value } : x)) })}
              />
              {gap.options.length > 2 && (
                <button
                  className="btn btn-icon"
                  title="Убрать"
                  onClick={() => onChange({ ...gap, options: gap.options.filter((x) => x.id !== o.id), correct: gap.correct === o.id ? null : gap.correct })}
                >
                  <Icon name="x" />
                </button>
              )}
            </div>
          ))}
          <button className="btn btn-ghost" onClick={() => onChange({ ...gap, options: [...gap.options, newPartItem()] })}>
            <Icon name="plus" /> Вариант
          </button>
        </>
      )}

      <div className="formula-actions">
        <button className="btn btn-ghost danger" onClick={onRemove}>
          Удалить пропуск
        </button>
        <button className="btn btn-primary" onClick={onClose}>
          Готово
        </button>
      </div>
    </div>
  );
}
