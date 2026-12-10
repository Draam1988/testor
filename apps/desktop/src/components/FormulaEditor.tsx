import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { MathfieldElement } from "mathlive";

// Шрифты MathLive лежат в public/ — работают без интернета.
MathfieldElement.fontsDirectory = "/mathlive-fonts";
MathfieldElement.soundsDirectory = null; // без звуков клавиш

interface Props {
  /** Исходная формула (правка) или "" (новая). */
  latex: string;
  /** Где показать окно — прямоугольник «кубика» или каретки. */
  anchor: DOMRect;
  onDone: (latex: string) => void; // "" — удалить формулу
  onCancel: () => void;
}

/** Кнопки панели: подпись → что вставить (#@ — выделенное, #? — место для ввода, #0 — внутри). */
const BUTTONS: [string, string, string][] = [
  ["a/b", "\\frac{#@}{#?}", "Дробь"],
  ["xⁿ", "#@^{#?}", "Степень"],
  ["xₙ", "#@_{#?}", "Индекс"],
  ["√", "\\sqrt{#0}", "Корень"],
  ["ⁿ√", "\\sqrt[#?]{#0}", "Корень n-й степени"],
  ["a b/c", "#?\\frac{#?}{#?}", "Смешанное число"],
  ["×", "\\times", "Умножить"],
  [":", "\\div", "Разделить"],
  ["·", "\\cdot", "Точка"],
  ["±", "\\pm", "Плюс-минус"],
  ["≤", "\\le", "Меньше или равно"],
  ["≥", "\\ge", "Больше или равно"],
  ["≠", "\\ne", "Не равно"],
  ["≈", "\\approx", "Приблизительно"],
  ["π", "\\pi", "Число пи"],
  ["°", "^{\\circ}", "Градус"],
  ["%", "\\%", "Процент"],
  ["∞", "\\infty", "Бесконечность"],
  ["∠", "\\angle", "Угол"],
  ["( )", "\\left(#0\\right)", "Скобки"],
  ["|x|", "\\left|#0\\right|", "Модуль"],
  ["{ система", "\\begin{cases}#0\\\\#?\\end{cases}", "Система"],
];

/** Всплывающее окно редактора одной формулы. */
export function FormulaEditor({ latex, anchor, onDone, onCancel }: Props) {
  const popRef = useRef<HTMLDivElement>(null);
  const fieldRef = useRef<MathfieldElement | null>(null);
  const [pos, setPos] = useState<{ left: number; top: number }>({ left: anchor.left, top: anchor.bottom + 6 });

  // Окно у каретки, но не за краем экрана.
  useLayoutEffect(() => {
    const pop = popRef.current;
    if (!pop) return;
    const { width, height } = pop.getBoundingClientRect();
    const left = Math.max(8, Math.min(anchor.left, window.innerWidth - width - 8));
    const below = anchor.bottom + 6;
    const top = below + height > window.innerHeight - 8 ? Math.max(8, anchor.top - height - 6) : below;
    setPos({ left, top });
  }, [anchor]);

  useEffect(() => {
    const mf = new MathfieldElement();
    mf.mathVirtualKeyboardPolicy = "manual"; // экранная клавиатура не нужна — у учителя настоящая
    mf.value = latex;
    fieldRef.current = mf;
    popRef.current?.querySelector(".formula-field")?.appendChild(mf);
    mf.focus();
    return () => mf.remove();
  }, []);

  // withoutPlaceholders: пустые места редактора (не заполненные «кубики») в формулу не попадают.
  const done = () => onDone((fieldRef.current?.getValue("latex-without-placeholders") ?? "").trim());

  // Щелчок вне окна = «Готово».
  useEffect(() => {
    const onDown = (e: MouseEvent) => {
      if (popRef.current && !popRef.current.contains(e.target as Node)) done();
    };
    document.addEventListener("mousedown", onDown, true);
    return () => document.removeEventListener("mousedown", onDown, true);
  });

  const insert = (what: string) => {
    const mf = fieldRef.current;
    if (!mf) return;
    mf.executeCommand(["insert", what]);
    mf.focus();
  };

  return (
    <div
      ref={popRef}
      className="formula-pop"
      style={{ left: pos.left, top: pos.top }}
      role="dialog"
      aria-label="Формула"
      onKeyDown={(e) => {
        if (e.key === "Enter") {
          e.preventDefault();
          done();
        } else if (e.key === "Escape") {
          e.preventDefault();
          e.stopPropagation();
          onCancel();
        }
      }}
    >
      <div className="formula-field" />
      <div className="formula-keys">
        {BUTTONS.map(([label, what, title]) => (
          <button key={label} className="btn btn-ghost" title={title} onMouseDown={(e) => e.preventDefault()} onClick={() => insert(what)}>
            {label}
          </button>
        ))}
      </div>
      <div className="formula-foot">
        <span className="small muted">
          Набирайте как в Word: <b>1/2</b> — дробь, <b>^</b> — степень, <b>_</b> — индекс, <b>sqrt</b> — корень. Enter — готово, Esc — отмена
        </span>
        <div className="formula-actions">
          {latex && (
            <button className="btn btn-ghost danger" onClick={() => onDone("")}>
              Удалить
            </button>
          )}
          <button className="btn btn-primary" onClick={done}>
            Готово
          </button>
        </div>
      </div>
    </div>
  );
}
