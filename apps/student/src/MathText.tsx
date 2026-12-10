import { useEffect, useMemo, useState } from "preact/hooks";
import { hasMath, mathToPlain } from "@testor/shared";

type Render = (text: string) => string;
/** Библиотека показа формул — когда загружена. */
let render: Render | null = null;
let loading: Promise<void> | null = null;
/** Библиотека формул грузится один раз и только когда формула действительно встретилась. */
const loadRenderer = (): Promise<void> =>
  (loading ??= import("@testor/math")
    .then((m) => {
      render = m.mathTextToHtml;
    })
    // Телефон не докачал библиотеку: неудача не запоминается — загрузка повторится.
    .catch((e: unknown) => {
      loading = null;
      throw e;
    }));

/** Текст с формулами. Пока библиотека грузится — текстовая замена формул. */
export function MathText({ text, class: className }: { text: string; class?: string }) {
  const math = hasMath(text);
  // Меняется, когда библиотека формул загрузилась.
  const [loaded, setLoaded] = useState(0);
  useEffect(() => {
    if (!math || render) return;
    let alive = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    // Не докачали библиотеку — повторяем с паузами, пока формула на экране.
    const attempt = (n: number) =>
      loadRenderer()
        .then(() => alive && setLoaded((v) => v + 1))
        .catch(() => {
          if (alive && n < 4) timer = setTimeout(() => attempt(n + 1), 1000 * 2 ** n);
        });
    attempt(1);
    return () => {
      alive = false;
      clearTimeout(timer);
    };
  }, [math]);
  // Рисуется сразу в момент показа: при смене вопроса не мигает формула предыдущего.
  const html = useMemo(() => (math && render ? render(text) : null), [text, math, loaded]);
  if (html === null) return <span class={className}>{math ? mathToPlain(text) : text}</span>;
  return <span class={className} dangerouslySetInnerHTML={{ __html: html }} />;
}
