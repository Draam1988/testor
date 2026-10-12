import { essayData, type Question } from "@testor/shared";

const LIMITS = [500, 1000, 2000, 5000];

/** «Развёрнутый ответ»: ученик пишет текст, проверяет учитель. */
export function EssayEditor({ question: q, onChange }: { question: Question; onChange: (q: Question) => void }) {
  const { maxLength } = essayData(q);
  const options = LIMITS.includes(maxLength) ? LIMITS : [...LIMITS, maxLength].sort((a, b) => a - b);
  return (
    <div className="essay-edit">
      <p className="small muted">Ответ ученик напишет сам. Проверяете вы — на пульте или в журнале.</p>
      <label className="meta-field">
        <span className="label">Не длиннее</span>
        <select className="select" value={maxLength} onChange={(e) => onChange({ ...q, data: { ...q.data, maxLength: Number(e.target.value) } })}>
          {options.map((n) => (
            <option key={n} value={n}>
              {n} символов
            </option>
          ))}
        </select>
      </label>
    </div>
  );
}
