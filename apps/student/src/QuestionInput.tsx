import {
  answerChoice,
  answerText,
  joinPassage,
  splitPassage,
  mathToPlain,
  type Answer,
  type ClozeParts,
  type MatchingParts,
  type OrderingParts,
  type PartItem,
  type PublicQuestion,
} from "@testor/shared";
import { assetUrl } from "./api";
import { Icon } from "./Icon";
import { MathText } from "./MathText";

/** Буквы вариантов ответа. */
export const LETTERS = "АБВГДЕЖЗИКЛМН";

interface Props {
  q: PublicQuestion;
  workId: string;
  /** Что показано: принятый ответ или черновик. */
  value: Answer | undefined;
  /** Ответ принят и не меняется (запрет перевыбора). */
  locked: boolean;
  /** `now = false` — текст, уходит периодической отправкой, а не на каждую букву. */
  onChange: (answer: Answer, now?: boolean) => void;
  onBlur: () => void;
}

/** Ввод ответа на вопрос любого типа. */
export function QuestionInput({ q, workId, value, locked, onChange, onBlur }: Props) {
  const image = (id: string | null) => (id ? <img class="q-img" src={assetUrl(workId, id)} alt="" loading="lazy" /> : null);

  if (q.type === "short") {
    return (
      <input
        class={`short-input${locked ? " locked" : ""}`}
        type="text"
        inputMode="text"
        autoComplete="off"
        autoCapitalize="off"
        spellcheck={false}
        enterKeyHint="done"
        maxLength={200}
        placeholder={q.data.numeric ? "Число, например 0,5 или 1/2" : "Ваш ответ"}
        readOnly={locked}
        value={answerText(value)}
        onInput={(e) => onChange((e.target as HTMLInputElement).value, false)}
        onBlur={onBlur}
      />
    );
  }

  if (q.type === "essay") {
    const text = answerText(value);
    const max = Number((q.data as { maxLength?: number }).maxLength) || 2000;
    return (
      <div class="essay">
        <textarea
          class={`essay-input${locked ? " locked" : ""}`}
          rows={6}
          autoCapitalize="sentences"
          placeholder="Ваш ответ"
          readOnly={locked}
          value={text}
          onInput={(e) => { const el = e.target as HTMLTextAreaElement; el.value = Array.from(el.value).slice(0, max).join(""); onChange(el.value, false); }}
          onBlur={onBlur}
        />
        <div class="essay-count">
          {Array.from(text).length} / {max}
        </div>
      </div>
    );
  }

  if (q.type === "cloze") {
    const parts = q.data as unknown as ClozeParts;
    const map = value && typeof value === "object" && !Array.isArray(value) ? (value as Record<string, string>) : {};
    const set = (id: string, v: string, now: boolean) => onChange({ ...map, [id]: v }, now);
    return (
      <div class="cloze">
        {splitPassage(parts.passage).map((p, i) => {
          if (p.kind === "text") return <MathText key={i} text={joinPassage([p])} />;
          if (p.kind === "math") return <MathText key={i} text={`$${p.value}$`} />;
          const gap = parts.gaps.find((g) => g.id === p.id);
          if (!gap) return null;
          if (gap.kind === "select") {
            return (
              <select
                key={i}
                class={`gap-select${locked ? " locked" : ""}`}
                disabled={locked}
                value={map[gap.id] ?? ""}
                onChange={(e) => set(gap.id, (e.target as HTMLSelectElement).value, true)}
              >
                <option value="">—</option>
                {gap.options.map((o) => (
                  <option key={o.id} value={o.id}>
                    {mathToPlain(o.text)}
                  </option>
                ))}
              </select>
            );
          }
          const text = map[gap.id] ?? "";
          return (
            <input
              key={i}
              class={`gap-input${locked ? " locked" : ""}`}
              type="text"
              inputMode="text"
              autoComplete="off"
              autoCapitalize="off"
              spellcheck={false}
              maxLength={100}
              readOnly={locked}
              style={{ width: `${Math.min(Math.max(text.length + 2, 6), 22)}ch` }}
              value={text}
              onInput={(e) => set(gap.id, (e.target as HTMLInputElement).value, false)}
              onBlur={onBlur}
            />
          );
        })}
      </div>
    );
  }

  if (q.type === "matching") {
    const parts = q.data as unknown as MatchingParts;
    const map = value && typeof value === "object" && !Array.isArray(value) ? (value as Record<string, string>) : {};
    const letterOf = (id: string) => LETTERS[parts.right.findIndex((r) => r.id === id)] ?? "";
    const taken = new Set(Object.values(map).filter(Boolean));
    const choose = (leftId: string, rightId: string) => {
      if (locked) return;
      const next: Record<string, string> = { ...map };
      // Повторное нажатие — снять; занятая буква переходит в эту строку.
      if (next[leftId] === rightId) next[leftId] = "";
      else {
        for (const k of Object.keys(next)) if (next[k] === rightId) next[k] = "";
        next[leftId] = rightId;
      }
      onChange(next);
    };
    return (
      <div class="matching">
        <div class="match-rights">
          {parts.right.map((r, i) => (
            <div key={r.id} class={`match-right${taken.has(r.id) ? " used" : ""}`}>
              <span class="match-letter">{LETTERS[i]}</span>
              <span class="match-text">
                <MathText text={r.text} />
                {image(r.imageId)}
              </span>
            </div>
          ))}
        </div>
        {parts.left.map((l, n) => (
          <div key={l.id} class="match-row">
            <div class="match-left">
              <span class="match-num">{n + 1}</span>
              <span class="match-text">
                <MathText text={l.text} />
                {image(l.imageId)}
              </span>
            </div>
            <div class="match-picks" role="radiogroup" aria-label={`Строка ${n + 1}`}>
              {parts.right.map((r, i) => {
                const on = map[l.id] === r.id;
                const busy = !on && taken.has(r.id);
                return (
                  <button
                    key={r.id}
                    role="radio"
                    aria-checked={on}
                    aria-label={`Вариант ${LETTERS[i]}`}
                    class={`match-pick${on ? " on" : ""}${busy ? " busy" : ""}`}
                    disabled={locked}
                    onClick={() => choose(l.id, r.id)}
                  >
                    {LETTERS[i]}
                  </button>
                );
              })}
            </div>
            {map[l.id] && <span class="sr-only">{letterOf(map[l.id])}</span>}
          </div>
        ))}
      </div>
    );
  }

  if (q.type === "ordering") {
    const parts = q.data as unknown as OrderingParts;
    const chosen = answerChoice(value);
    const touched = chosen.length === parts.items.length;
    const byId = new Map<string, PartItem>(parts.items.map((i) => [i.id, i]));
    const list = touched ? chosen.map((id) => byId.get(id)).filter((x): x is PartItem => !!x) : parts.items;
    const move = (from: number, to: number) => {
      if (locked || to < 0 || to >= list.length) return;
      const ids = list.map((i) => i.id);
      const [x] = ids.splice(from, 1);
      ids.splice(to, 0, x);
      onChange(ids);
    };
    return (
      <div class="ordering">
        {list.map((it, i) => (
          <div key={it.id} class="order-item">
            <span class="order-num">{i + 1}</span>
            <span class="order-text">
              <MathText text={it.text} />
              {image(it.imageId)}
            </span>
            <span class="order-btns">
              <button class="order-btn" disabled={locked || i === 0} aria-label="Выше" onClick={() => move(i, i - 1)}>
                <Icon name="up" size={18} />
              </button>
              <button class="order-btn" disabled={locked || i === list.length - 1} aria-label="Ниже" onClick={() => move(i, i + 1)}>
                <Icon name="dn" size={18} />
              </button>
            </span>
          </div>
        ))}
        {!touched && !locked && (
          <button class="btn btn-secondary btn-block order-save" onClick={() => onChange(list.map((i) => i.id))}>
            Порядок верный — сохранить
          </button>
        )}
      </div>
    );
  }

  // Один ответ, несколько ответов, верно / неверно.
  const selected = answerChoice(value);
  const multiple = q.type === "multiple";
  const choose = (optionId: string) => {
    if (locked) return;
    const next = !multiple ? [optionId] : selected.includes(optionId) ? selected.filter((id) => id !== optionId) : [...selected, optionId];
    onChange(next);
  };
  return (
    <div class="options">
      {q.options.map((o, i) => {
        const on = selected.includes(o.id);
        return (
          <button
            key={o.id}
            class={`opt${on ? " on" : ""}${locked ? " locked" : ""}`}
            aria-disabled={locked}
            role={!multiple ? "radio" : "checkbox"}
            aria-checked={on}
            onClick={() => choose(o.id)}
          >
            <span class={!multiple ? "mark radio" : "mark"}>
              {on && (!multiple ? <span class="dot" /> : <Icon name="check" size={13} stroke={2.2} />)}
            </span>
            <span class="opt-body">
              <MathText text={o.text} />
              {image(o.imageId)}
            </span>
            <span class="opt-letter">{LETTERS[i] ?? ""}</span>
          </button>
        );
      })}
    </div>
  );
}
