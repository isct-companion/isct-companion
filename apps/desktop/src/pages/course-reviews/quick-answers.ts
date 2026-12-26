import { useState } from "react";

/** What the person set on one course's row. */
export type Quick = { tag: string; score: number | string };

/** The rows of "Review my courses", by course. The page keeps them, so
 * looking at a course's reviews loses no answer, nor that they are on their
 * way. */
export function useQuickAnswers() {
  const [quick, setQuick] = useState<Record<string, Quick>>({});
  const [term, setTerm] = useState<string>();
  const [sending, setSending] = useState(false);
  return { quick, setQuick, term, setTerm, sending, setSending };
}
