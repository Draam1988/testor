// Мелкие помехи списыванию: пустой вопрос на скрытой странице, выделение, водяной знак.
import { useEffect } from "preact/hooks";
import type { RefObject } from "preact";

/** Поля ответа живут как обычно: выделение, вставка, меню. */
const inField = (target: EventTarget | null) => target instanceof Element && !!target.closest("input, textarea, select");

/**
 * Страница скрыта — вопрос не виден (снимок в списке приложений, предпросмотр). Прозрачность, а не
 * удаление: поле ввода не теряет ни текста, ни места.
 */
export function useQuestionGuard(root: RefObject<HTMLElement | null>, ready: boolean) {
  useEffect(() => {
    const el = root.current;
    if (!ready || !el) return;
    const cover = () => el.classList.add("away");
    const update = () => el.classList.toggle("away", document.visibilityState !== "visible");
    const refuse = (e: Event) => { if (!inField(e.target)) e.preventDefault(); };
    const refused = ["copy", "contextmenu", "dragstart"];
    update();
    document.addEventListener("visibilitychange", update);
    window.addEventListener("pagehide", cover);
    window.addEventListener("pageshow", update);
    for (const kind of refused) el.addEventListener(kind, refuse);
    return () => {
      document.removeEventListener("visibilitychange", update);
      window.removeEventListener("pagehide", cover);
      window.removeEventListener("pageshow", update);
      for (const kind of refused) el.removeEventListener(kind, refuse);
    };
  }, [ready]);
}

/** Имя ученика узором поверх вопроса: на снимке экрана видно, чей он. */
export function watermark(name: string): string {
  const text = Array.from(name).slice(0, 40).join("").replace(/&/g, "&amp;").replace(/</g, "&lt;");
  const width = Math.max(180, Array.from(name).slice(0, 40).length * 9 + 40);
  // Наклонённая надпись должна целиком поместиться в плитку.
  const height = Math.round(width * 0.31 + 50);
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}"><text x="50%" y="${height / 2}" text-anchor="middle" transform="rotate(-18 ${width / 2} ${height / 2})" font-family="sans-serif" font-size="15" fill="#808080" fill-opacity="0.28">${text}</text></svg>`;
  return `url("data:image/svg+xml,${encodeURIComponent(svg)}")`;
}
