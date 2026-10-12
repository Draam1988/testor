import { ICON_PATHS, type IconName } from "@testor/shared";

/** Линейный значок из набора дизайна. Цвет — currentColor. */
export function Icon({ name, size = 15, stroke = 1.5 }: { name: IconName; size?: number; stroke?: number }) {
  return (
    <svg
      class="icon"
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      stroke-width={stroke}
      stroke-linecap="round"
      stroke-linejoin="round"
      aria-hidden="true"
    >
      {ICON_PATHS[name].map((d) => (
        <path key={d} d={d} />
      ))}
    </svg>
  );
}
