import { useCallback, useRef, useState } from "react";

/** Something said for a while: `show(value, ms)` replaces what is there and
 * takes it away after `ms`; without `ms` it stays until the next `show`. */
export function useExpiring<T>() {
  const [value, setValue] = useState<T>();
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const show = useCallback((next: T | undefined, ms?: number) => {
    clearTimeout(timer.current);
    setValue(() => next);
    if (ms) timer.current = setTimeout(() => setValue(undefined), ms);
  }, []);
  return [value, show] as const;
}
