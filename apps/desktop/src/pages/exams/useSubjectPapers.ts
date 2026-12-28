import { useCallback, useEffect, useRef, useState } from "react";
import type {
  ExamAction,
  ExamSubject,
  ExamSubjectPage,
} from "../../generated/persistence";
import type { Call } from "./ExamList";

/** How Core opens a subject: a course by its id, so Core can put its own
 * class's teachers first, or a search hit by its code. */
export type SubjectAction = Extract<
  ExamAction,
  { kind: "subject" | "courseSubject" }
>;
/** One subject's past papers under their row: the page, the subjects a
 * course maps to when there are several, or a failure. */
export type SubjectPapersState = {
  page?: ExamSubjectPage;
  subjects?: ExamSubject[];
  failed?: boolean;
  /** The page's `generation` this was read at. */
  generation: number;
};
/** A subject the list needs: `open` when its papers are on screen. */
export type WantedPapers = { action: SubjectAction; open: boolean };

/** The past papers the list shows, by the caller's keys. A wanted subject is
 * read once; an open one is read again when `generation` moves on. Signing
 * out forgets them all. */
export function useSubjectPapers(
  call: Call,
  enabled: boolean,
  connected: boolean,
  generation: number,
  wanted: Map<string, WantedPapers>,
) {
  const [papers, setPapers] = useState<Record<string, SubjectPapersState>>({});
  // Bumped when the account goes, so an answer still on its way is dropped.
  const account = useRef(0);
  useEffect(() => {
    if (connected) return;
    account.current += 1;
    setPapers({});
  }, [connected]);

  const load = useCallback(
    async (key: string, action: SubjectAction) => {
      const asked = account.current;
      // A refresh keeps what is shown until the new answer arrives.
      setPapers((all) => ({
        ...all,
        [key]: { ...all[key], failed: undefined, generation },
      }));
      // The row says when its papers did not load; a toast would repeat it
      // for every exam in the list.
      const answer = await call(action, { quiet: true });
      if (asked !== account.current) return;
      setPapers((all) => {
        const shown = all[key];
        return {
          ...all,
          [key]:
            answer?.kind === "subject"
              ? { page: answer.value, generation }
              : answer?.kind === "subjects"
                ? { subjects: answer.value, generation }
                : {
                    ...shown,
                    failed: !shown?.page && !shown?.subjects,
                    generation,
                  },
        };
      });
    },
    [call, generation],
  );
  /** Reads a subject again in the order it was opened with. */
  const reload = useCallback(
    (key: string, action: SubjectAction) => {
      const page = papers[key]?.page;
      return load(
        key,
        page
          ? { kind: "subject", code: page.subject.code, classId: page.classId }
          : action,
      );
    },
    [load, papers],
  );

  const needs = [...wanted]
    .map(([key, { open }]) => (open ? `${key}*` : key))
    .join(" ");
  useEffect(() => {
    if (!enabled || !connected) return;
    for (const [key, { action, open }] of wanted)
      if (!papers[key] || (open && papers[key].generation !== generation))
        void reload(key, action);
    // `needs` stands for `wanted`; an answer arriving asks for nothing more.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [enabled, connected, generation, needs]);

  return { papers, load, reload };
}
