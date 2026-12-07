import { createElement, useMemo, type ComponentType } from "react";
import {
  EMPTY_WORKSPACE,
  type ReminderLeadOptions,
} from "../generated/persistence";
import type { Workspace } from "../lib/model";
import type { SchoolRecords } from "./desktop-bridge";
import {
  scheduleAnswers,
  useScheduleQuery,
  type ScheduleQuery,
} from "./core-query";
import { isCancelledError } from "@tanstack/react-query";
import { freshAnswer, queryClient } from "./query-client";

/** What a page can ask Core for by name: workspace records, and the school
 * records only the shell shows. */
export type ShellRecords = Workspace &
  Pick<SchoolRecords, "lmsCourses" | "freshness" | "pageAvailability"> & {
    readonly reminderLeadOptions: ReminderLeadOptions;
  };
export type RecordField = keyof ShellRecords;

type RecordsAnswer = Record<string, unknown> &
  Pick<ShellRecords, "reminderLeadOptions">;

const recordsQuery = (fields: readonly RecordField[]): ScheduleQuery => ({
  kind: "records",
  fields: [...new Set(fields)].sort(),
});

/** Fields a page left out read as empty, never as missing. */
const complete = (answer: RecordsAnswer): ShellRecords => ({
  ...EMPTY_WORKSPACE,
  lmsCourses: [],
  freshness: {},
  pageAvailability: {},
  ...answer,
});

/** Core's records for `fields` now, from the query cache when it holds a
 * current answer; for an edit that starts from what is stored. */
export async function fetchRecords(
  fields: readonly RecordField[],
): Promise<ShellRecords> {
  const query = recordsQuery(fields);
  for (;;) {
    try {
      const answer = await queryClient.fetchQuery({
        queryKey: ["schedule", [query]],
        queryFn: ({ signal }) =>
          freshAnswer(() => scheduleAnswers<[RecordsAnswer]>([query]), signal),
      });
      return complete(answer.value[0]);
    } catch (error) {
      // A reload cancels every read in flight to start afresh; this one
      // reads again rather than fail the edit or check waiting on it.
      if (!isCancelledError(error)) throw error;
    }
  }
}

/**
 * The records a page shows, only `fields` (settings, the device, terms and
 * the current term always come along), cached until Core says what they
 * read changed. Courses come as every shell shows them: Core applies the
 * person's own names and picks the colour. An answer Core reports unchanged
 * keeps its object (`query-client`), so pages do not render again for it.
 */
export function useRecords(
  fields: readonly RecordField[],
  enabled = true,
): ShellRecords | undefined {
  const answer = useScheduleQuery<RecordsAnswer>(
    recordsQuery(fields),
    enabled,
  ).value;
  return useMemo(() => answer && complete(answer), [answer]);
}

/** `Body` fed with its own records instead of the shell's: it renders once
 * Core answered for `fields`. */
export function withRecords<P extends { data: Workspace }>(
  fields: readonly RecordField[],
  Body: ComponentType<P>,
): ComponentType<Omit<P, "data">> {
  function WithRecords(props: Omit<P, "data">) {
    const data = useRecords(fields);
    return data
      ? createElement(Body, { ...props, data } as unknown as P)
      : null;
  }
  WithRecords.displayName = `WithRecords(${Body.displayName ?? Body.name})`;
  return WithRecords;
}
