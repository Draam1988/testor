import type { ReactNode } from "react";
import { Icon } from "./Icon";

/** Радиокнопка дизайна: кружок с точкой. */
export function Radio({
  checked,
  onChange,
  disabled,
  inline,
  children,
}: {
  checked: boolean;
  onChange: () => void;
  disabled?: boolean;
  inline?: boolean;
  children: ReactNode;
}) {
  return (
    <label className={inline ? "radio inline" : "radio"} style={disabled ? { opacity: 0.45, cursor: "not-allowed" } : undefined}>
      <input type="radio" checked={checked} disabled={disabled} onChange={onChange} />
      <span className="dot" />
      <span>{children}</span>
    </label>
  );
}

/** Флажок дизайна: квадрат с галочкой золотом. */
export function Check({
  checked,
  onChange,
  inline,
  disabled,
  children,
}: {
  checked: boolean;
  onChange: (v: boolean) => void;
  inline?: boolean;
  disabled?: boolean;
  children: ReactNode;
}) {
  return (
    <label className={inline ? "check inline" : "check"} style={disabled ? { opacity: 0.45, cursor: "not-allowed" } : undefined}>
      <input type="checkbox" checked={checked} disabled={disabled} onChange={(e) => onChange(e.target.checked)} />
      <span className="box">
        <Icon name="check" size={12} stroke={2.2} />
      </span>
      <span>{children}</span>
    </label>
  );
}
