import { useTimeout } from "@mantine/hooks";
import { useEffect, useState } from "react";

/** Lowers itself after two seconds, for a button that says what it just did
 * ("Copied", "Added"). */
export function useBriefFlag() {
  const [on, setOn] = useState(false);
  const { start, clear } = useTimeout(() => setOn(false), 2000);
  // An effect, so a page hidden meanwhile starts the wait again when shown.
  useEffect(() => {
    if (on) start();
    return clear;
  }, [on, start, clear]);
  return [on, setOn] as const;
}
