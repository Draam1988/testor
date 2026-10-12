import { useEffect, useState } from "react";
import { hasMath, mathToPlain } from "@testor/shared";

type Render = (text: string) => string;
let renderer: Promise<Render> | null = null;
/** Библиотека формул грузится один раз и только когда формула действительно встретилась. */
const loadRenderer = () => (renderer ??= import("@testor/math").then((m) => m.mathTextToHtml));

/** Текст с формулами. Пока библиотека грузится — текстовая замена формул. */
export function MathText({ text, className }: { text: string; className?: string }) {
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
  if (!math) return <span className={className}>{text}</span>;
  if (html === null) return <span className={className}>{mathToPlain(text)}</span>;
  return <span className={className} dangerouslySetInnerHTML={{ __html: html }} />;
}
