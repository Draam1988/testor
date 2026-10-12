import { useEffect, useState } from "react";
import { answerChoice, answerIsEmpty, answerText, type Answer, type TestDoc } from "@testor/shared";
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
              {q.type === "short" ? "Введите ответ" : q.type === "multiple" ? "Выберите все верные ответы" : "Выберите один ответ"}
            </div>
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
