import { useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  clozeData,
  DEFAULT_GRADE_SCALE,
  joinPassage,
  mathToPlain,
  splitPassage,
  type Question,
  type TestDoc,
} from "@testor/shared";
import { assetSrc, hasVariants, variantQuestions } from "../model";
import { count, POINTS } from "../text";
import { Icon } from "../components/Icon";
import { MathText } from "../components/MathText";
import { answerKey, paperQuestion, type PaperBody } from "./paperOrder";
import "./print.css";

interface Props {
  doc: TestDoc;
  onClose: () => void;
}

type What = "test" | "key" | "both";

const randomVariant = () => 10 + Math.floor(Math.random() * 90);

/** Печать теста и ключа ответов на листах A4. Печатается системным диалогом (там же «Сохранить как PDF»). */
export function PrintView({ doc, onClose }: Props) {
  const [what, setWhat] = useState<What>("both");
  const [large, setLarge] = useState(false);
  const [shuffle, setShuffle] = useState(false);
  const [variant, setVariant] = useState(randomVariant);
  const [lines, setLines] = useState(4);

  // Варианты теста: печатается выбранный или все подряд.
  const several = hasVariants(doc);
  const [which, setWhich] = useState<string>("all");
  const sheets = useMemo(() => {
    const list = several ? doc.variants.filter((v) => which === "all" || v.id === which) : [null];
    return list.map((v) => ({
      name: v ? v.name : null,
      rows: variantQuestions(doc, v?.id ?? null).map((q) => ({ q, body: paperQuestion(q, variant + (v ? v.name.length : 0), shuffle) })),
    }));
  }, [doc, several, which, variant, shuffle]);

  const print = () => {
    // В WKWebView на macOS window.print() может не открыть диалог — печатаем средствами окна.
    if (navigator.userAgent.includes("Mac") && "__TAURI_INTERNALS__" in window) {
      invoke("print_window").catch(() => window.print());
    } else window.print();
  };

  const image = (id: string | null) => (id && doc.assets[id] ? <img className="print-img" src={assetSrc(doc.assets[id])} alt="" /> : null);


  return (
    <div className="print-root">
      <div className="print-controls">
        <div className="seg" role="radiogroup" aria-label="Что печатать">
          {(
            [
              ["test", "Тест"],
              ["key", "Ключ"],
              ["both", "Тест и ключ"],
            ] as [What, string][]
          ).map(([id, label]) => (
            <button key={id} role="radio" aria-checked={what === id} className={what === id ? "on" : ""} onClick={() => setWhat(id)}>
              {label}
            </button>
          ))}
        </div>
        {several && (
          <label className="meta-field">
            <span className="label">Вариант теста</span>
            <select className="select" value={which} onChange={(e) => setWhich(e.target.value)}>
              <option value="all">Все варианты</option>
              {doc.variants.map((v) => (
                <option key={v.id} value={v.id}>
                  {v.name}
                </option>
              ))}
            </select>
          </label>
        )}
        <label className="check inline">
          <input type="checkbox" checked={large} onChange={(e) => setLarge(e.target.checked)} />
          <span className="box">
            <Icon name="check" size={12} stroke={2.2} />
          </span>
          <span>Крупный шрифт</span>
        </label>
        <label className="check inline">
          <input type="checkbox" checked={shuffle} onChange={(e) => setShuffle(e.target.checked)} />
          <span className="box">
            <Icon name="check" size={12} stroke={2.2} />
          </span>
          <span>Перемешать варианты</span>
        </label>
        {shuffle && (
          <span className="print-variant">
            Вариант №
            <input
              className="input short num"
              type="number"
              min={1}
              value={variant}
              onChange={(e) => setVariant(Math.max(1, Math.round(e.target.valueAsNumber) || 1))}
            />
            <button className="btn btn-ghost" onClick={() => setVariant(randomVariant())}>
              другой
            </button>
          </span>
        )}
        <label className="meta-field">
          <span className="label">Строк для развёрнутого</span>
          <input
            className="input short num"
            type="number"
            min={1}
            max={20}
            value={lines}
            onChange={(e) => setLines(Math.min(20, Math.max(1, Math.round(e.target.valueAsNumber) || 4)))}
          />
        </label>
        <span style={{ flex: 1 }} />
        <button className="btn btn-primary" onClick={print}>
          Печать…
        </button>
        <button className="btn btn-secondary" onClick={onClose}>
          Закрыть
        </button>
      </div>

      <div className={`print-pages${large ? " large" : ""}`}>
        {sheets.map(({ name, rows }) => (
          <div key={name ?? "single"} className="print-variant-group">
        {what !== "key" && (
          <div className="print-sheet">
            <div className="print-head">
              <div className="print-title">{doc.title.trim() || "Без названия"}</div>
              {(name || shuffle) && <div className="print-variant-mark">{[name, shuffle ? `шифр ${variant}` : null].filter(Boolean).join(" · ")}</div>}
            </div>
            <div className="print-fill">
              Фамилия, имя <span className="print-line wide" /> Класс <span className="print-line short" /> Дата <span className="print-line short" />
            </div>
            <div className="print-rule" />
            {rows.map(({ q, body }, i) => (
              <div key={q.id} className="print-q">
                <div className="print-q-head">
                  <span className="print-q-text">
                    <b>{i + 1}.</b> {q.type === "cloze" ? <MathText text={q.text} /> : <MathText text={q.text} />}
                    {typeHint(q) && <i className="print-hint"> ({typeHint(q)})</i>}
                  </span>
                  <span className="print-points">{count(q.points, POINTS)}</span>
                </div>
                {image(q.imageId)}
                <PaperBodyView q={q} body={body} image={image} lines={lines} />
              </div>
            ))}
          </div>
        )}

        {what !== "test" && (
          <div className={`print-sheet key${what === "both" ? " after" : ""}`}>
            <div className="print-title">
              Ключ · {doc.title.trim() || "Без названия"}{name ? ` · ${name}` : ""}
            </div>
            <table className="print-key">
              <thead>
                <tr>
                  <th>№</th>
                  <th>Ответ</th>
                  <th>Баллы</th>
                </tr>
              </thead>
              <tbody>
                {rows.map(({ q, body }, i) => (
                  <tr key={q.id}>
                    <td>{i + 1}</td>
                    <td>
                      <MathText text={answerKey(q, body)} />
                    </td>
                    <td>{q.points}</td>
                  </tr>
                ))}
              </tbody>
            </table>
            <p className="print-scale">
              Всего {count(rows.reduce((n, r) => n + r.q.points, 0), POINTS)}. Шкала: «5» — от {DEFAULT_GRADE_SCALE.five}%, «4» — от {DEFAULT_GRADE_SCALE.four}%, «3» — от{" "}
              {DEFAULT_GRADE_SCALE.three}%.
            </p>
          </div>
        )}
          </div>
        ))}
      </div>
    </div>
  );
}

function typeHint(q: Question): string {
  switch (q.type) {
    case "multiple":
      return "несколько ответов";
    case "ordering":
      return "запишите номера в правильном порядке";
    case "matching":
      return "впишите букву";
    default:
      return "";
  }
}

function PaperBodyView({
  q,
  body,
  image,
  lines,
}: {
  q: Question;
  body: PaperBody;
  image: (id: string | null) => React.ReactNode;
  lines: number;
}) {
  switch (body.kind) {
    case "choice":
      return (
        <div className="print-options">
          {body.options.map((o) => (
            <span key={o.id} className="print-opt">
              <span className={body.multiple ? "print-box" : "print-circle"} />{" "}
              {q.type === "truefalse" ? null : <b>{o.letter} </b>}
              <MathText text={o.text} />
              {image(o.imageId)}
            </span>
          ))}
        </div>
      );
    case "short":
      return (
        <div className="print-answer">
          Ответ: <span className="print-line wide" />
        </div>
      );
    case "matching":
      return (
        <div className="print-match">
          <div className="print-match-right">
            {body.right.map((r) => (
              <span key={r.id}>
                <b>{r.letter}</b> <MathText text={r.text} />
                {image(r.imageId)}
              </span>
            ))}
          </div>
          <div className="print-match-left">
            {body.left.map((l) => (
              <span key={l.id}>
                {l.num}) <MathText text={l.text} />
                {image(l.imageId)} <span className="print-line short" />
              </span>
            ))}
          </div>
        </div>
      );
    case "ordering":
      return (
        <>
          <div className="print-options">
            {body.items.map((it, i) => (
              <span key={it.id} className="print-opt">
                <b>{i + 1})</b> <MathText text={it.text} />
                {image(it.imageId)}
              </span>
            ))}
          </div>
          <div className="print-answer">
            Порядок: <span className="print-line wide" />
          </div>
        </>
      );
    case "cloze": {
      const d = clozeData(q);
      return (
        <div className="print-passage">
          {splitPassage(d.passage).map((p, i) => {
            if (p.kind === "text") return <MathText key={i} text={joinPassage([p])} />;
            if (p.kind === "math") return <MathText key={i} text={`$${p.value}$`} />;
            const g = d.gaps.find((x) => x.id === p.id);
            if (g?.kind === "select") return <span key={i}>({g.options.map((o) => mathToPlain(o.text)).join(" / ")})</span>;
            return <span key={i} className="print-line mid" />;
          })}
        </div>
      );
    }
    case "essay":
      return (
        <div className="print-essay">
          {Array.from({ length: lines }, (_, i) => (
            <div key={i} className="print-essay-line" />
          ))}
        </div>
      );
  }
}
