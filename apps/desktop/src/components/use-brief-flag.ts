import { useState } from "react";
import { useTimeout } from "usehooks-ts";

/** Lowers itself after two seconds, for a button that says what it just did
 * ("Copied", "Added"). */
export function useBriefFlag() {
  const [on, setOn] = useState(false);
  useTimeout(() => setOn(false), on ? 2000 : null);
  return [on, setOn] as const;
}
