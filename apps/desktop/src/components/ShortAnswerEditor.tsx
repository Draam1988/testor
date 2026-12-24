import { useEffect, useState } from "react";
import { shortData, type Question } from "@testor/shared";
import { Check } from "./Controls";
import { Icon } from "./Icon";

/** «Краткий ответ»: верные записи ответа, числовой режим и допуск. */
export function ShortAnswerEditor({ question: q, onChange }: { question: Question; onChange: (q: Question) => void }) {
  const d = shortData(q);
  const [focus, setFocus] = useState<number | null>(null);
  const set = (patch: Partial<typeof d>) => onChange({ ...q, data: { ...d, ...patch } });
  const setAnswer = (i: number, text: string) => set({ answers: d.answers.map((a, j) => (j === i ? text : a)) });

  useEffect(() => {
    if (focus === null) return;
    document.querySelector<HTMLInputElement>(`[data-short="${focus}"]`)?.focus();
    setFocus(null);
  }, [focus]);

  return (
    <div className="short-edit">
      <div className="options-title">
        <span className="kicker">Верный ответ</span>
        <span className="hint">можно несколько записей: 0,5 · 1/2 · половина</span>
      </div>
      {d.answers.map((a, i) => (
        <div key={i} className="option">
          <span className="correct-mark on">
            <Icon name="check" size={12} stroke={2.2} />
          </span>
          <input
            data-short={i}
            className="option-text"
            placeholder={i === 0 ? "Например, 0,5" : "Ещё одна запись"}
            value={a}
            onChange={(e) => setAnswer(i, e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                set({ answers: [...d.answers.slice(0, i + 1), "", ...d.answers.slice(i + 1)] });
                setFocus(i + 1);
              } else if (e.key === "Backspace" && !a && d.answers.length > 1) {
                e.preventDefault();
                set({ answers: d.answers.filter((_, j) => j !== i) });
                setFocus(Math.max(0, i - 1));
              }
            }}
          />
          {d.answers.length > 1 && (
            <button className="btn btn-icon" title="Удалить запись" onClick={() => set({ answers: d.answers.filter((_, j) => j !== i) })}>
              <Icon name="x" />
            </button>
          )}
        </div>
      ))}
      <div className="options-foot">
        <button
          className="btn btn-ghost"
          onClick={() => {
            set({ answers: [...d.answers, ""] });
            setFocus(d.answers.length);
          }}
        >
          <Icon name="plus" /> Ещё запись ответа
        </button>
        <span className="small muted">
          Регистр, ё/е, лишние пробелы, запятая или точка — не важны{!d.exact && ". Числа сравниваются по величине: 0,5 = 1/2. Несокращённую дробь (2/4) программа не засчитает, если её нет среди записей"}
        </span>
      </div>
      <div className="short-numeric">
        <Check checked={!!d.exact} onChange={(exact) => set(exact ? { exact, numeric: false, tolerance: null } : { exact: undefined })}>
          Только точная запись <span className="hint">— 0,5 вместо 1/2 или 1.1 вместо 1.10 не засчитать</span>
        </Check>
        {!d.exact && (
          <Check checked={d.numeric} onChange={(numeric) => set({ numeric })}>
            Числовой ответ <span className="hint">— только число: 0,5 = 0.5 = 1/2</span>
          </Check>
        )}
        {d.numeric && !d.exact && (
          <label className="meta-field">
            <span className="label">Допуск ±</span>
            <input
              className="input short num"
              type="number"
              min={0}
              step="any"
              placeholder="0"
              value={d.tolerance ?? ""}
              onChange={(e) => set({ tolerance: Number.isFinite(e.target.valueAsNumber) ? e.target.valueAsNumber : null })}
            />
          </label>
        )}
      </div>
    </div>
  );
}
