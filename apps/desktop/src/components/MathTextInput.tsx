import { forwardRef, useImperativeHandle, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { joinPassage, mathToPlain, splitPassage, type PassagePart } from "@testor/shared";
import { loadMath, mathLoaded } from "../mathLoader";
import { FormulaEditor } from "./FormulaEditor";
import { imageFromClipboard, pastedParts } from "../model";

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
  /** Пропуски {{id}} как «кубики» (поле текста с пропусками). */
  gaps?: GapChips;
}

/** Показ и правка пропусков-«кубиков» в тексте. */
export interface GapChips {
  /** Меняется, когда меняются подписи кубиков, — тогда поле перестраивается. */
  signature: string;
  label: (id: string) => string;
  onOpen: (id: string, anchor: DOMRect) => void;
  /** Ctrl/Cmd+G. */
  onShortcut?: () => void;
}

/** Действия над полем снаружи (кнопки «Сделать пропуском»). */
export interface MathTextHandle {
  /** Выделенный текст вне формул и пропусков ("" — нет выделения). */
  selectedText: () => string;
  /** Заменить выделение (или вставить в каретку) пропуском-«кубиком». */
  insertGap: (id: string) => void;
}

interface EditorState {
  latex: string;
  anchor: DOMRect;
  chip: HTMLElement | null;
  range: Range | null;
}

/** Содержимое поля → строка. «Кубик» формулы — её LaTeX, <br> и блоки — переводы строк. */
function serialize(root: HTMLElement): string {
  const parts: PassagePart[] = [];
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
        if (child.classList.contains("gap-chip")) {
          flush();
          parts.push({ kind: "gap", id: child.dataset.gap ?? "" });
        } else if (child.classList.contains("math-chip")) {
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
  return joinPassage(parts);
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

function makeGapChip(id: string, gaps: GapChips): HTMLElement {
  const chip = document.createElement("span");
  chip.className = "gap-chip";
  chip.contentEditable = "false";
  chip.dataset.gap = id;
  chip.textContent = gaps.label(id);
  return chip;
}

function build(root: HTMLElement, value: string, multiline: boolean, gaps?: GapChips) {
  root.textContent = "";
  for (const seg of splitPassage(value)) {
    if (seg.kind === "gap") {
      if (gaps) root.appendChild(makeGapChip(seg.id, gaps));
      else root.appendChild(document.createTextNode(`{{${seg.id}}}`));
    } else if (seg.kind === "math") root.appendChild(makeChip(seg.value));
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
export const MathTextInput = forwardRef<MathTextHandle, Props>(function MathTextInput({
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
  gaps,
}, handle) {
  const ref = useRef<HTMLDivElement>(null);
  /** Каретка / выделение на момент ухода фокуса (кнопки панели). */
  const savedRange = useRef<Range | null>(null);
  /** Последнее значение, отданное наружу: DOM перестраивается только при чужом значении (иначе прыгает каретка). */
  const lastEmitted = useRef<string | null>(null);
  const lastSignature = useRef<string | null>(null);
  const [editor, setEditor] = useState<EditorState | null>(null);

  useLayoutEffect(() => {
    const el = ref.current;
    const signature = gaps?.signature ?? "";
    if (!el || (value === lastEmitted.current && signature === lastSignature.current)) return;
    build(el, value, !!multiline, gaps);
    lastEmitted.current = value;
    lastSignature.current = signature;
  }, [value, multiline, gaps?.signature]);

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

  const usableRange = (): Range | null => {
    const el = ref.current;
    if (!el) return null;
    const sel = window.getSelection();
    const live = sel && sel.rangeCount ? sel.getRangeAt(0) : null;
    if (live && el.contains(live.startContainer)) return live.cloneRange();
    return savedRange.current && el.contains(savedRange.current.startContainer) ? savedRange.current.cloneRange() : null;
  };

  useImperativeHandle(handle, () => ({
    selectedText: () => {
      const r = usableRange();
      if (!r || r.collapsed) return "";
      const frag = r.cloneContents();
      if (frag.querySelector(".math-chip, .gap-chip")) return "";
      return r.toString().trim();
    },
    insertGap: (id: string) => {
      const el = ref.current;
      if (!el || !gaps) return;
      let r = usableRange();
      if (!r) {
        r = document.createRange();
        r.selectNodeContents(el);
        r.collapse(false);
      }
      r.deleteContents();
      const chip = makeGapChip(id, gaps);
      r.insertNode(chip);
      const after = document.createRange();
      after.setStartAfter(chip);
      after.collapse(true);
      const sel = window.getSelection();
      sel?.removeAllRanges();
      sel?.addRange(after);
      el.focus();
      emit();
    },
  }));

  const caretRange = (): Range | null => {
    const el = ref.current;
    const sel = window.getSelection();
    if (!el || !sel || !sel.rangeCount) return null;
    const r = sel.getRangeAt(0);
    return el.contains(r.startContainer) ? r.cloneRange() : null;
  };

  /** Вставленное с формулами: формулы — «кубиками», каретка — после вставленного. */
  const insertParts = (parts: ReturnType<typeof pastedParts>) => {
    const range = caretRange();
    if (!range) return;
    const fragment = document.createDocumentFragment();
    for (const part of parts) {
      if (part.kind === "math") fragment.append(makeChip(part.value));
      else part.value.split("\n").forEach((line, i) => fragment.append(...(i ? [document.createElement("br")] : []), line));
    }
    // Пустой хвост: каретке нужно место после «кубика».
    const tail = document.createTextNode("\u200b");
    fragment.append(tail);
    range.deleteContents();
    range.insertNode(fragment);
    range.setStartAfter(tail);
    range.collapse(true);
    const sel = window.getSelection();
    sel?.removeAllRanges();
    sel?.addRange(range);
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
        onBlur={() => {
          const sel = window.getSelection();
          if (sel && sel.rangeCount && ref.current?.contains(sel.getRangeAt(0).startContainer)) savedRange.current = sel.getRangeAt(0).cloneRange();
        }}
        onKeyDown={(e) => {
          if (gaps?.onShortcut && (e.metaKey || e.ctrlKey) && (e.key === "g" || e.key === "G" || e.code === "KeyG")) {
            e.preventDefault();
            gaps.onShortcut();
            return;
          }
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
          const gap = (e.target as HTMLElement).closest<HTMLElement>(".gap-chip");
          if (gap && gaps) {
            gaps.onOpen(gap.dataset.gap ?? "", gap.getBoundingClientRect());
            return;
          }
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
          const parts = pastedParts(text);
          if (parts.some((x) => x.kind === "math")) insertParts(parts);
          else document.execCommand("insertText", false, text);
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
});
