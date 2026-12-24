import { useEffect, useState } from "preact/hooks";
import { wakeShown } from "./api";

/** Показ «ВНИМАНИЕ» после звонка учителя: красный треугольник и вибрация; оверлей висит 2,5 секунды и исчезает сам. Страница скрыта — ждёт возвращения. */
export function WakeUp({ token }: { token: string | null }) {
  const [visible, setVisible] = useState(true);

  useEffect(() => {
    let timer = 0;
    const show = () => {
      if (timer || document.visibilityState !== "visible") return;
      navigator.vibrate?.([200, 100, 200]);
      timer = window.setTimeout(() => setVisible(false), 2500);
      // Не дошло — учитель увидит «показано» меньше, чем было: номера у напоминания нет, счёт приблизительный.
      if (token) wakeShown(token).catch(() => {});
    };
    show();
    document.addEventListener("visibilitychange", show);
    return () => {
      clearTimeout(timer);
      document.removeEventListener("visibilitychange", show);
    };
  }, []);

  if (!visible) return null;
  return (
    <div class="wake-up" role="alert">
      <div class="wake-up-icon">
        {/* Залитый треугольник с восклицательным знаком — свой SVG для полноэкранного оверлея. */}
        <svg width={72} height={72} viewBox="0 0 24 24" fill="none" aria-hidden="true">
          <path d="M10.29 3.86L1.82 18a2 2 0 0 0 1.71 3h16.94a2 2 0 0 0 1.71-3L13.71 3.86a2 2 0 0 0-3.42 0z" fill="currentColor" />
          <path d="M12 9v4" stroke="white" stroke-width={2} stroke-linecap="round" stroke-linejoin="round" />
          <path d="M12 17h.01" stroke="white" stroke-width={2} stroke-linecap="round" stroke-linejoin="round" />
        </svg>
      </div>
      <h1>ВНИМАНИЕ</h1>
      <p class="wake-up-hint">Учитель напоминает — вернитесь к работе</p>
    </div>
  );
}
