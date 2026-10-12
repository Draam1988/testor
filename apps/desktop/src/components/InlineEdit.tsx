import { useEffect, useRef, useState } from "react";

interface Props {
  value: string;
  onSave: (value: string) => Promise<void> | void;
  onCancel: () => void;
  placeholder?: string;
}

/** Поле для правки на месте: Enter или уход с поля — сохранить, Esc — отменить. */
export function InlineEdit({ value, onSave, onCancel, placeholder }: Props) {
  const [text, setText] = useState(value);
  const ref = useRef<HTMLInputElement>(null);
  const done = useRef(false);

  useEffect(() => {
    ref.current?.select();
  }, []);

  const save = () => {
    if (done.current) return;
    done.current = true;
    if (text.trim() && text.trim() !== value) onSave(text.trim());
    else onCancel();
  };

  return (
    <input
      ref={ref}
      className="inline-edit"
      autoFocus
      value={text}
      placeholder={placeholder}
      onChange={(e) => setText(e.target.value)}
      onBlur={save}
      onKeyDown={(e) => {
        if (e.key === "Enter") save();
        if (e.key === "Escape") {
          done.current = true;
          onCancel();
        }
      }}
    />
  );
}
