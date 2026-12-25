import { errorText } from "../lib/error-text";
import {
  keepPreviousData,
  useQuery,
  type QueryKey,
} from "@tanstack/react-query";
import { useState } from "react";
import type { WorkspaceChange } from "../generated/persistence";
import { freshAnswer, queryClient, type CoreAnswer } from "./query-client";

export type QueryState<T> = {
  value?: T;
  error?: string;
  pending: boolean;
  /** Reading its key again after a commit, its last answer on screen. */
  refreshing?: boolean;
  retry?: () => void;
};

/** The revision of the records a view family reads: a reload, or a commit
 * naming any change it reads, makes a new one. */
export const viewRevision = (
  revisions: Readonly<Partial<Record<WorkspaceChange | "all", number>>>,
  reads: readonly WorkspaceChange[],
) =>
  [revisions.all ?? 0, ...reads.map((change) => revisions[change] ?? 0)].join(
    ":",
  );

/** A view's answer and the changes Core computed it from. */
export type ViewAnswer<T> = CoreAnswer<T>;

/** `values` as last shown together: while one of their reads refreshes, all
 * keep what they showed, so what one commit changed across several reads
 * shows in one render rather than one per read. */
export function useShownTogether<T extends readonly unknown[]>(
  values: T,
  refreshing: boolean,
): T {
  const [shown, setShown] = useState(values);
  if (!refreshing && values.some((value, index) => value !== shown[index]))
    setShown(values);
  return refreshing ? shown : values;
}

/** A Core view that names what it read (`reads`, `seq`), as `useViewQuery`
 * caches it under `key`. */
export function useCoreView<
  T extends { reads: readonly WorkspaceChange[]; seq: number },
>(key: QueryKey, load: () => Promise<T>, enabled = true): QueryState<T> {
  return useViewQuery<T>(
    key,
    async () => {
      const value = await load();
      return { value, reads: value.reads, seq: value.seq };
    },
    enabled,
  );
}

/** Core's answer to `key`, cached until Core says what it read changed
 * (`query-client`). While a new key or a refresh loads, the last answer
 * stays on screen; a late answer for an old key never replaces it. */
export function useViewQuery<T>(
  key: QueryKey,
  load: () => Promise<ViewAnswer<T>>,
  enabled = true,
  keepPrevious = true,
): QueryState<T> {
  const query = useQuery(
    {
      queryKey: key,
      queryFn: ({ signal }) => freshAnswer(load, signal),
      enabled,
      placeholderData: keepPrevious ? keepPreviousData : undefined,
    },
    queryClient,
  );
  if (!enabled) return { pending: false };
  return {
    value: query.data?.value,
    pending: query.isFetching || query.isPlaceholderData || query.isPending,
    refreshing: query.isRefetching && !query.isPlaceholderData,
    error: query.error ? errorText(query.error) : undefined,
    retry: () => void query.refetch(),
  };
}
