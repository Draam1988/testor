// Ленивая загрузка библиотеки показа формул (MathJax): только когда формула встретилась.
import type * as MathLib from "@testor/math";

let lib: typeof MathLib | null = null;
let loading: Promise<typeof MathLib> | null = null;

export const loadMath = () => (loading ??= import("@testor/math").then((m) => (lib = m)));
/** Библиотека, если уже загружена. */
export const mathLoaded = () => lib;
