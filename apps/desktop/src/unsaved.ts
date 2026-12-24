// Введено, но не сохранено (балл, комментарий): раздел под таким окном нельзя молча сменить, а программу — закрыть.
import { useEffect, useSyncExternalStore } from "react";

let count = 0;
const listeners = new Set<() => void>();
const change = (by: number) => {
  count += by;
  listeners.forEach((f) => f());
};

export const hasUnsaved = () => count > 0;
const subscribe = (f: () => void) => {
  listeners.add(f);
  return () => void listeners.delete(f);
};
export const useHasUnsaved = () => useSyncExternalStore(subscribe, hasUnsaved);

/** Пока `dirty` — на экране есть несохранённое. */
export function useUnsaved(dirty: boolean) {
  useEffect(() => {
    if (!dirty) return;
    change(1);
    return () => change(-1);
  }, [dirty]);
}
