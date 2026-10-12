import { useEffect, useState } from "preact/hooks";
import { hasMath, mathToPlain } from "@testor/shared";

type Render = (text: string) => string;
let renderer: Promise<Render> | null = null;
/** Библиотека формул грузится один раз и только когда формула действительно встретилась. */
const loadRenderer = () => (renderer ??= import("@testor/math").then((m) => m.mathTextToHtml));

/** Текст с формулами. Пока библиотека грузится — текстовая замена формул. */
export function MathText({ text, class: className }: { text: string; class?: string }) {
  const math = hasMath(text);
  const [html, setHtml] = useState<string | null>(null);
  useEffect(() => {
    if (!math) return;
    let alive = true;
    loadRenderer().then((render) => alive && setHtml(render(text)));
    return () => {
      alive = false;
    };
  }, [text, math]);
  if (!math) return <span class={className}>{text}</span>;
  if (html === null) return <span class={className}>{mathToPlain(text)}</span>;
  return <span class={className} dangerouslySetInnerHTML={{ __html: html }} />;
}
