import { useRef, useState } from "react";
import { clozeData, joinPassage, splitPassage, type ClozeData, type ClozeGap, type Question } from "@testor/shared";
import { newGap, syncGaps } from "../model";
import { Icon } from "./Icon";
import { GapPopover } from "./GapPopover";
import { MathTextInput, type MathTextHandle } from "./MathTextInput";

interface Props {
  question: Question;
  onChange: (q: Question) => void;
}

const gapLabel = (g: ClozeGap | undefined) => {
  if (!g) return "пропуск";
  const text =
    g.kind === "select" ? g.options.find((o) => o.id === g.correct)?.text : g.answers.find((a) => a.trim());
  return text?.trim() || "пропуск";
};

/** «Пропуски в тексте»: задание, текст с пропусками-«кубиками», настройки каждого пропуска. */
export function ClozeEditor({ question: q, onChange }: Props) {
  const d = clozeData(q);
  const field = useRef<MathTextHandle>(null);
  const [open, setOpen] = useState<{ id: string; anchor: DOMRect } | null>(null);
  const [canWrap, setCanWrap] = useState(false);
  /** Пропуск, чья метка уже в тексте, а настройки ещё не записаны (между insertGap и onChange). */
  const pendingGap = useRef<ClozeGap | null>(null);

  const setData = (data: ClozeData) => onChange({ ...q, data: syncGaps(data) as unknown as Record<string, unknown> });

  /** Выделенный текст → пропуск (ввод, верный ответ — выделенное слово). */
  const wrapSelection = () => {
    const text = field.current?.selectedText() ?? "";
    if (!text) return;
    const gap = newGap({ answers: [text] });
    // Поле отдаст новый passage через onChange; настройки добавляем вместе с ним.
    pendingGap.current = gap;
    field.current!.insertGap(gap.id);
  };
  const addEmpty = () => {
    const gap = newGap();
    pendingGap.current = gap;
    field.current?.insertGap(gap.id);
    setOpen({ id: gap.id, anchor: new DOMRect(window.innerWidth / 2 - 100, window.innerHeight / 3, 200, 20) });
  };
  const onPassage = (passage: string) => {
    const gaps = [...d.gaps];
    const pend = pendingGap.current;
    if (pend && passage.includes(`{{${pend.id}}}`) && !gaps.some((g) => g.id === pend.id)) gaps.push(pend);
    pendingGap.current = null;
    setData({ passage, gaps });
  };

  const patchGap = (gap: ClozeGap) => setData({ ...d, gaps: d.gaps.map((g) => (g.id === gap.id ? gap : g)) });
  const removeGap = (id: string) => {
    const g = d.gaps.find((x) => x.id === id);
    const text = gapLabel(g) === "пропуск" ? "" : gapLabel(g);
    const passage = joinPassage(splitPassage(d.passage).map((p) => (p.kind === "gap" && p.id === id ? { kind: "text" as const, value: text } : p)));
    setOpen(null);
    setData({ passage, gaps: d.gaps });
  };

  const signature = d.gaps.map((g) => `${g.id}:${gapLabel(g)}`).join("|");
  const openGap = open ? d.gaps.find((g) => g.id === open.id) : undefined;

  return (
    <div className="cloze-edit">
      <div className="options-title">
        <span className="kicker">Задание</span>
      </div>
      <MathTextInput
        className="input"
        placeholder="Например: Вставьте пропущенные слова"
        value={q.text}
        onChange={(text) => onChange({ ...q, text })}
      />
      <div className="options-title">
        <span className="kicker">Текст с пропусками</span>
        <span className="hint">выделите слово и нажмите «Сделать пропуском»</span>
      </div>
      <div className="cloze-tools" onMouseDown={(e) => e.preventDefault()}>
        <button
          className="btn btn-secondary"
          disabled={!canWrap}
          title="Сделать выделенное слово пропуском (Ctrl/Cmd+G)"
          onClick={wrapSelection}
        >
          Сделать пропуском
        </button>
        <button className="btn btn-ghost" onClick={addEmpty}>
          <Icon name="plus" /> Пропуск
        </button>
      </div>
      <div onMouseUp={() => setCanWrap(!!field.current?.selectedText())} onKeyUp={() => setCanWrap(!!field.current?.selectedText())}>
        <MathTextInput
          ref={field}
          multiline
          className="input qtext-input"
          placeholder="Столица Франции — Париж. Выделите «Париж» и сделайте его пропуском."
          value={d.passage}
          onChange={onPassage}
          gaps={{
            signature,
            label: (id) => gapLabel(d.gaps.find((g) => g.id === id)),
            onOpen: (id, anchor) => setOpen({ id, anchor }),
            onShortcut: wrapSelection,
          }}
        />
      </div>
      {open && openGap && (
        <GapPopover
          gap={openGap}
          anchor={open.anchor}
          onChange={patchGap}
          onRemove={() => removeGap(open.id)}
          onClose={() => setOpen(null)}
        />
      )}
    </div>
  );
}
