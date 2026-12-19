import { useState } from "react";
import { useTimeout } from "usehooks-ts";

/** How long a button says what it just did ("Copied", "Added"). */
const SHOWN_MS = 2000;

/**
 * A flag a button raises after its action succeeded and lowers by itself
 * after two seconds, so the label it swaps in never outlives the moment.
 */
export function useBriefFlag() {
  const [on, setOn] = useState(false);
  useTimeout(() => setOn(false), on ? SHOWN_MS : null);
  return [on, setOn] as const;
}
