import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { joinMath, mathToPlain, splitMath, type MathSegment } from "@testor/shared";
import { loadMath, mathLoaded } from "../mathLoader";
import { FormulaEditor } from "./FormulaEditor";
import { imageFromClipboard } from "../model";

interface Props {
  /** Строка с формулами $…$. */
  value: string;
  onChange: (value: string) => void;
  placeholder?: string;
  /** Вопрос — да (Enter = новая строка), вариант — нет. */
  multiline?: boolean;
  /** Чтобы выглядеть как прежний textarea/input. */
  className?: string;
  autoFocus?: boolean;
  onKeyDown?: (e: React.KeyboardEvent) => void;
  /** Картинка из буфера обмена. */
  onPasteImage?: (file: File) => void;
  /** data-option="…" для фокуса извне. */
  dataAttr?: Record<string, string>;
  /** Кнопка ∑ справа (добавляет формулу в конец). */
  children?: ReactNode;
}

interface EditorState {
  latex: string;
  anchor: DOMRect;
  chip: HTMLElement | null;
  range: Range | null;
}

/** Содержимое поля → строка. «Кубик» формулы — её LaTeX, <br> и блоки — переводы строк. */
function serialize(root: HTMLElement): string {
  const parts: MathSegment[] = [];
  let text = "";
  const flush = () => {
    if (text) parts.push({ kind: "text", value: text });
    text = "";
  };
  const walk = (node: Node, top: boolean) => {
    node.childNodes.forEach((child, i) => {
      if (child.nodeType === Node.TEXT_NODE) {
        text += (child.textContent ?? "").replace(/​/g, "");
      } else if (child instanceof HTMLElement) {
        if (child.classList.contains("math-chip")) {
          flush();
          const latex = child.dataset.latex ?? "";
          if (latex.trim()) parts.push({ kind: "math", value: latex });
        } else if (child.tagName === "BR") {
          // Последний <br> — служебный (браузер держит им пустую строку).
          const isLast = top && i === node.childNodes.length - 1;
          if (!isLast) text += "\n";
        } else {
          if (text && !text.endsWith("\n")) text += "\n";
          walk(child, false);
        }
      }
    });
  };
  walk(root, true);
  flush();
  return joinMath(parts);
}

function fillChip(chip: HTMLElement) {
  const latex = chip.dataset.latex ?? "";
  const m = mathLoaded();
  if (m) chip.innerHTML = m.latexToSvg(latex);
  else {
    chip.textContent = mathToPlain(`$${latex}$`);
    loadMath().then((lib) => {
      if (chip.isConnected) chip.innerHTML = lib.latexToSvg(latex);
    });
  }
}

function makeChip(latex: string): HTMLElement {
  const chip = document.createElement("span");
  chip.className = "math-chip";
  chip.contentEditable = "false";
  chip.dataset.latex = latex;
  fillChip(chip);
  return chip;
}

function build(root: HTMLElement, value: string, multiline: boolean) {
  root.textContent = "";
  for (const seg of splitMath(value)) {
    if (seg.kind === "math") root.appendChild(makeChip(seg.value));
    else {
      seg.value.split("\n").forEach((line, i) => {
        if (i) root.appendChild(document.createElement("br"));
        if (line) root.appendChild(document.createTextNode(line));
      });
    }
  }
  // Строка, оканчивающаяся переводом, нуждается в служебном <br>, иначе она не видна.
  if (multiline && value.endsWith("\n")) root.appendChild(document.createElement("br"));
}

/** Поле текста с формулами-«кубиками». Alt+= или ∑ — вставить формулу, щелчок по кубику — править. */
export function MathTextInput({
  value,
  onChange,
  placeholder,
  multiline,
  className,
  autoFocus,
  onKeyDown,
  onPasteImage,
  dataAttr,
  children,
}: Props) {
  const ref = useRef<HTMLDivElement>(null);
  /** Последнее значение, отданное наружу: DOM перестраивается только при чужом значении (иначе прыгает каретка). */
  const lastEmitted = useRef<string | null>(null);
  const [editor, setEditor] = useState<EditorState | null>(null);

  useLayoutEffect(() => {
    const el = ref.current;
    if (!el || value === lastEmitted.current) return;
    build(el, value, !!multiline);
    lastEmitted.current = value;
  }, [value, multiline]);

  useLayoutEffect(() => {
    if (!autoFocus || !ref.current) return;
    ref.current.focus();
    const sel = window.getSelection();
    if (sel) {
      const r = document.createRange();
      r.selectNodeContents(ref.current);
      r.collapse(false);
      sel.removeAllRanges();
      sel.addRange(r);
    }
  }, [autoFocus]);

  const emit = () => {
    const el = ref.current;
    if (!el) return;
    const s = serialize(el);
    // Пустое поле — без служебных <br>, чтобы сработал плейсхолдер.
    if (!s && el.childNodes.length) el.textContent = "";
    lastEmitted.current = s;
    onChange(s);
  };

  const caretRange = (): Range | null => {
    const el = ref.current;
    const sel = window.getSelection();
    if (!el || !sel || !sel.rangeCount) return null;
    const r = sel.getRangeAt(0);
    return el.contains(r.startContainer) ? r.cloneRange() : null;
  };

  const openNew = () => {
    const el = ref.current;
    if (!el) return;
    let range = caretRange();
    if (!range) {
      range = document.createRange();
      range.selectNodeContents(el);
      range.collapse(false);
    }
    let anchor = range.getBoundingClientRect();
    if (!anchor.width && !anchor.height && !anchor.left) anchor = el.getBoundingClientRect();
    setEditor({ latex: "", anchor, chip: null, range });
  };

  const finish = (latex: string) => {
    const el = ref.current;
    const st = editor;
    setEditor(null);
    if (!el || !st) return;
    el.focus();
    if (st.chip) {
      if (latex) {
        st.chip.dataset.latex = latex;
        fillChip(st.chip);
      } else st.chip.remove();
    } else if (latex && st.range) {
      const chip = makeChip(latex);
      st.range.deleteContents();
      st.range.insertNode(chip);
      const after = document.createRange();
      after.setStartAfter(chip);
      after.collapse(true);
      const sel = window.getSelection();
      sel?.removeAllRanges();
      sel?.addRange(after);
    }
    emit();
  };

  return (
    <>
      <div
        ref={ref}
        className={`mti ${className ?? ""}`}
        contentEditable
        suppressContentEditableWarning
        role="textbox"
        aria-multiline={!!multiline}
        spellCheck
        data-placeholder={placeholder}
        {...dataAttr}
        onInput={emit}
        onKeyDown={(e) => {
          if (e.altKey && (e.key === "=" || e.code === "Equal")) {
            e.preventDefault();
            openNew();
            return;
          }
          if (e.key === "Enter") {
            e.preventDefault();
            if (multiline) {
              document.execCommand("insertLineBreak");
              emit();
              return;
            }
          }
          onKeyDown?.(e);
        }}
        onClick={(e) => {
          const chip = (e.target as HTMLElement).closest<HTMLElement>(".math-chip");
          if (chip) setEditor({ latex: chip.dataset.latex ?? "", anchor: chip.getBoundingClientRect(), chip, range: null });
        }}
        onPaste={(e) => {
          const file = imageFromClipboard(e);
          if (file && onPasteImage) {
            e.preventDefault();
            onPasteImage(file);
            return;
          }
          // Только текст, без оформления из Word и страниц.
          e.preventDefault();
          let text = e.clipboardData.getData("text/plain");
          if (!multiline) text = text.replace(/\s*\n\s*/g, " ");
          document.execCommand("insertText", false, text);
          // Формулы $…$ во вставленном тексте становятся «кубиками».
          const el = ref.current;
          if (el) {
            build(el, serialize(el), !!multiline);
            el.focus();
            const sel = window.getSelection();
            const r = document.createRange();
            r.selectNodeContents(el);
            r.collapse(false);
            sel?.removeAllRanges();
            sel?.addRange(r);
          }
          emit();
        }}
      />
      {children && (
        <span
          onMouseDown={(e) => e.preventDefault()}
          onClick={() => {
            const el = ref.current;
            if (!el) return;
            const range = document.createRange();
            range.selectNodeContents(el);
            range.collapse(false);
            setEditor({ latex: "", anchor: el.getBoundingClientRect(), chip: null, range });
          }}
        >
          {children}
        </span>
      )}
      {editor && <FormulaEditor latex={editor.latex} anchor={editor.anchor} onDone={finish} onCancel={() => { setEditor(null); ref.current?.focus(); }} />}
    </>
  );
}
