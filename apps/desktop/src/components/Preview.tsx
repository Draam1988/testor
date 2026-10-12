import { useEffect, useState } from "react";
import {
  answerChoice,
  answerIsEmpty,
  answerText,
  clozeData,
  joinPassage,
  mathToPlain,
  matchingData,
  orderingData,
  splitPassage,
  type Answer,
  type PartItem,
  type Question,
  type TestDoc,
} from "@testor/shared";
import { assetSrc } from "../model";
import { Icon } from "./Icon";
import { MathText } from "./MathText";

interface Props {
  doc: TestDoc;
  startIndex: number;
  onClose: () => void;
}

/** Предпросмотр теста так, как его увидит ученик на телефоне. Ответы никуда не сохраняются. */
export function Preview({ doc, startIndex, onClose }: Props) {
  const [index, setIndex] = useState(Math.min(startIndex, doc.questions.length - 1));
  const [answers, setAnswers] = useState<Record<string, Answer>>({});
  const q = doc.questions[index];
  const chosen = answerChoice(answers[q?.id]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
      if (e.key === "ArrowRight") setIndex((i) => Math.min(i + 1, doc.questions.length - 1));
      if (e.key === "ArrowLeft") setIndex((i) => Math.max(i - 1, 0));
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [doc.questions.length, onClose]);

  if (!q) return null;

  const choose = (optionId: string) =>
    setAnswers((a) => ({
      ...a,
      [q.id]:
        q.type !== "multiple"
          ? [optionId]
          : chosen.includes(optionId)
            ? chosen.filter((id) => id !== optionId)
            : [...chosen, optionId],
    }));

  const image = (id: string | null) => (id && doc.assets[id] ? <img src={assetSrc(doc.assets[id])} alt="" /> : null);

  const total = doc.questions.length;
  return (
    <div className="backdrop preview-backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="preview-close">
        <span className="kicker" style={{ color: "#ebe5dc" }}>
          Предпросмотр
        </span>
        <button className="btn btn-secondary preview-close-btn" onClick={onClose}>
          <Icon name="x" /> Закрыть
        </button>
      </div>
      <div className="phone">
        <div className="phone-screen">
          <div className="ph-top">
            <span className="ph-title">{doc.title || "Без названия"}</span>
            <span className="ph-timer">15:00</span>
          </div>
          <div className="ph-map" style={total <= 6 ? { gridTemplateColumns: `repeat(${total}, 1fr)` } : undefined}>
            {doc.questions.map((qq, i) => (
              <button
                key={qq.id}
                className={i === index ? "cur" : !answerIsEmpty(answers[qq.id]) ? "done" : ""}
                onClick={() => setIndex(i)}
              >
                {i + 1}
              </button>
            ))}
          </div>
          <div className="ph-body">
            <div className="ph-kicker">
              Вопрос {index + 1} из {total}
            </div>
            <div className="ph-qtext"><MathText text={q.text} /></div>
            {image(q.imageId)}
            <div className="ph-hint">
              {q.type === "essay"
                ? "Напишите развёрнутый ответ"
                : q.type === "short"
                ? "Введите ответ"
                : q.type === "multiple"
                  ? "Выберите все верные ответы"
                  : q.type === "cloze"
                    ? "Заполните пропуски"
                    : q.type === "matching"
                    ? "Сопоставьте: для каждой строки выберите букву"
                    : q.type === "ordering"
                      ? "Расставьте по порядку кнопками ↑ ↓"
                      : "Выберите один ответ"}
            </div>
            {q.type === "essay" && (
              <textarea
                className="ph-input"
                style={{ height: 120, padding: 10 }}
                placeholder="Ваш ответ"
                value={answerText(answers[q.id])}
                onChange={(e) => setAnswers((a) => ({ ...a, [q.id]: e.target.value }))}
              />
            )}
            {q.type === "cloze" && <PreviewCloze q={q} value={answers[q.id]} onChange={(v) => setAnswers((a) => ({ ...a, [q.id]: v }))} />}
            {q.type === "matching" && <PreviewMatching q={q} value={answers[q.id]} onChange={(v) => setAnswers((a) => ({ ...a, [q.id]: v }))} image={image} />}
            {q.type === "ordering" && <PreviewOrdering q={q} value={answers[q.id]} onChange={(v) => setAnswers((a) => ({ ...a, [q.id]: v }))} image={image} />}
            {q.type === "short" && (
              <input
                className="ph-input"
                placeholder="Ваш ответ"
                value={answerText(answers[q.id])}
                onChange={(e) => setAnswers((a) => ({ ...a, [q.id]: e.target.value }))}
              />
            )}
            {q.options.map((o) => {
              const on = chosen.includes(o.id);
              return (
                <button key={o.id} className={on ? "ph-opt on" : "ph-opt"} onClick={() => choose(o.id)}>
                  <span className={q.type !== "multiple" ? "ph-mark radio" : "ph-mark"}>
                    {on && (q.type !== "multiple" ? <span className="ph-dot" /> : <Icon name="check" size={11} stroke={2.2} />)}
                  </span>
                  <span className="ph-opt-body">
                    <MathText text={o.text} />
                    {image(o.imageId)}
                  </span>
                </button>
              );
            })}
          </div>
          <div className="ph-nav">
            <button disabled={index === 0} onClick={() => setIndex(index - 1)}>
              Назад
            </button>
            <button className="primary" disabled={index === total - 1} onClick={() => setIndex(index + 1)}>
              Далее
            </button>
          </div>
        </div>
      </div>
      <p className="preview-note">Так тест увидит ученик. Стрелки ← → листают вопросы.</p>
    </div>
  );
}

const LETTERS = "АБВГДЕЖЗИКЛМН";

/** Стабильное перемешивание на время жизни компонента (в предпросмотре ответ не проверяется). */
function useShuffled<T extends { id: string }>(items: T[]): T[] {
  const [order] = useState(() => {
    const ids = items.map((i) => i.id);
    for (let i = ids.length - 1; i > 0; i--) {
      const j = Math.floor(Math.random() * (i + 1));
      [ids[i], ids[j]] = [ids[j], ids[i]];
    }
    return ids;
  });
  return order.map((id) => items.find((i) => i.id === id)).filter((x): x is T => !!x);
}

type ImageFn = (id: string | null) => React.ReactNode;

function PreviewMatching({ q, value, onChange, image }: { q: Question; value: Answer | undefined; onChange: (a: Answer) => void; image: ImageFn }) {
  const d = matchingData(q);
  const rights: PartItem[] = useShuffled([
    ...d.pairs.map((p) => ({ id: p.id, text: p.right, imageId: p.rightImageId })),
    ...d.extras,
  ]);
  const map = value && typeof value === "object" && !Array.isArray(value) ? (value as Record<string, string>) : {};
  const choose = (left: string, right: string) => {
    const next = { ...map };
    if (next[left] === right) next[left] = "";
    else {
      for (const k of Object.keys(next)) if (next[k] === right) next[k] = "";
      next[left] = right;
    }
    onChange(next);
  };
  return (
    <div className="ph-match">
      <div className="ph-match-rights">
        {rights.map((r, i) => (
          <div key={r.id}>
            <b>{LETTERS[i]}</b> <MathText text={r.text} />
            {image(r.imageId)}
          </div>
        ))}
      </div>
      {d.pairs.map((p, n) => (
        <div key={p.id} className="ph-match-row">
          <div>
            {n + 1}. <MathText text={p.left} />
            {image(p.leftImageId)}
          </div>
          <div className="ph-match-picks">
            {rights.map((r, i) => (
              <button key={r.id} className={map[p.id] === r.id ? "on" : ""} onClick={() => choose(p.id, r.id)}>
                {LETTERS[i]}
              </button>
            ))}
          </div>
        </div>
      ))}
    </div>
  );
}

function PreviewOrdering({ q, value, onChange, image }: { q: Question; value: Answer | undefined; onChange: (a: Answer) => void; image: ImageFn }) {
  const items = useShuffled(orderingData(q).items);
  const chosen = answerChoice(value);
  const list = chosen.length === items.length ? chosen.map((id) => items.find((i) => i.id === id)).filter((x): x is PartItem => !!x) : items;
  const move = (from: number, to: number) => {
    if (to < 0 || to >= list.length) return;
    const ids = list.map((i) => i.id);
    const [x] = ids.splice(from, 1);
    ids.splice(to, 0, x);
    onChange(ids);
  };
  return (
    <div className="ph-order">
      {list.map((it, i) => (
        <div key={it.id} className="ph-order-item">
          <span>{i + 1}</span>
          <span className="ph-order-text">
            <MathText text={it.text} />
            {image(it.imageId)}
          </span>
          <button disabled={i === 0} onClick={() => move(i, i - 1)}>↑</button>
          <button disabled={i === list.length - 1} onClick={() => move(i, i + 1)}>↓</button>
        </div>
      ))}
    </div>
  );
}

function PreviewCloze({ q, value, onChange }: { q: Question; value: Answer | undefined; onChange: (a: Answer) => void }) {
  const d = clozeData(q);
  const map = value && typeof value === "object" && !Array.isArray(value) ? (value as Record<string, string>) : {};
  return (
    <div className="ph-cloze">
      {splitPassage(d.passage).map((p, i) => {
        if (p.kind === "text") return <MathText key={i} text={joinPassage([p])} />;
        if (p.kind === "math") return <MathText key={i} text={`$${p.value}$`} />;
        const gap = d.gaps.find((g) => g.id === p.id);
        if (!gap) return null;
        return gap.kind === "select" ? (
          <select key={i} value={map[gap.id] ?? ""} onChange={(e) => onChange({ ...map, [gap.id]: e.target.value })}>
            <option value="">—</option>
            {gap.options.map((o) => (
              <option key={o.id} value={o.id}>
                {mathToPlain(o.text)}
              </option>
            ))}
          </select>
        ) : (
          <input key={i} value={map[gap.id] ?? ""} onChange={(e) => onChange({ ...map, [gap.id]: e.target.value })} />
        );
      })}
    </div>
  );
}
