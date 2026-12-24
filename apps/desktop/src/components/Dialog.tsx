import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";

export interface DialogButton<T extends string> {
  id: T;
  label: string;
  kind?: "primary" | "danger";
}

interface DialogRequest<T extends string> {
  title: string;
  text?: ReactNode;
  buttons: DialogButton<T>[];
  resolve: (id: T | null) => void;
}

/**
 * Диалог с выбором на промисах: `const choice = await ask({...})`.
 * Esc или клик мимо окна возвращает null.
 */
export function useDialog() {
  const [req, setReq] = useState<DialogRequest<string> | null>(null);

  const ask = useCallback(
    <T extends string>(opts: { title: string; text?: ReactNode; buttons: DialogButton<T>[] }) =>
      new Promise<T | null>((resolve) =>
        setReq({ ...opts, resolve: resolve as (id: string | null) => void }),
      ),
    [],
  );

  const close = (id: string | null) => {
    req?.resolve(id);
    setReq(null);
  };

  const element = req && <Dialog req={req} onClose={close} />;
  return [element, ask] as const;
}

function Dialog({ req, onClose }: { req: DialogRequest<string>; onClose: (id: string | null) => void }) {
  // Фокус всегда в окне, иначе Enter достанется полю под ним. Нет главной кнопки — на первой безопасной.
  const focusRef = useRef<HTMLButtonElement>(null);
  const focused = req.buttons.find((b) => b.kind === "primary") ?? req.buttons.find((b) => b.kind !== "danger");

  useEffect(() => {
    focusRef.current?.focus();
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose(null);
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  return (
    <div className="backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose(null)}>
      <div className="dialog" role="dialog" aria-modal="true" aria-label={req.title}>
        <h3>{req.title}</h3>
        {req.text && <div className="dialog-text">{req.text}</div>}
        <div className="dialog-actions">
          {req.buttons.map((b) => (
            <button
              key={b.id}
              ref={b === focused ? focusRef : undefined}
              className={b.kind === "primary" ? "btn btn-primary" : b.kind === "danger" ? "btn btn-secondary danger" : "btn btn-secondary"}
              onClick={() => onClose(b.id)}
            >
              {b.label}
            </button>
          ))}
        </div>
      </div>
    </div>
  );
}
