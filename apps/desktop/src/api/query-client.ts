import { QueryClient } from "@tanstack/react-query";
import { useSyncExternalStore } from "react";
import type { WorkspaceChange } from "@app/generated/persistence";

class SupersededAnswer extends Error {
  constructor() {
    super("Core snapshot was superseded by a newer commit.");
  }
}

/**
 * The one cache of Core's answers (`approach/frontend-query-cache`). Core
 * decides when an answer is stale, so nothing here goes stale by time:
 *
 * 1. each answer names the changes it read; a commit or `workspace-changed`
 *    naming one of them invalidates it;
 * 2. each answer carries Core's commit sequence read before its data; one
 *    older than a change it reads is fetched again;
 * 3. a reload (startup, a lost race, an import) or a new day in Tokyo
 *    refetches every query; the window coming back does not;
 * 4. no answer is copied elsewhere, and nothing is updated optimistically;
 * 5. a value whose content digest Core reports unchanged keeps the object
 *    already shown, so nothing renders again for it (`keepUnchanged`).
 */
export const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      staleTime: Infinity,
      // Core answers from this device; TanStack would otherwise pause every
      // read while the system reports no network.
      networkMode: "always",
      structuralSharing: (shown, next) => keepUnchanged(shown, next),
      gcTime: 5 * 60_000,
      // TanStack owns the wait and cancellation; a burst must neither spin
      // the UI thread nor turn a known-stale answer into an infinite cache hit.
      retry: (_count, error) => error instanceof SupersededAnswer,
      retryDelay: (attempt) => Math.min(50 * 2 ** attempt, 250),
      refetchOnWindowFocus: false,
      refetchOnReconnect: false,
    },
    // The same for what a button does.
    mutations: { networkMode: "always" },
  },
});

/** What a cached answer holds besides its value. */
export type CoreAnswer<T> = {
  value: T;
  reads: readonly WorkspaceChange[];
  seq: number;
  /** Core's digest of each value of a batch, in order. */
  hashes?: readonly string[];
};

/** `next`, keeping each value of `shown` whose digest Core reports the same:
 * Core decides what is unchanged, the shell compares nothing itself. An
 * answer that differs in nothing is `shown` itself: TanStack shares every
 * render's placeholder through this too, and a new object each time would
 * render again forever. An answer without digests replaces the shown one. */
function keepUnchanged(shown: unknown, next: unknown): unknown {
  const before = shown as CoreAnswer<unknown[]> | undefined;
  const after = next as CoreAnswer<unknown[]>;
  if (!before?.hashes || !after?.hashes) return next;
  let kept = before.hashes.length === after.hashes.length;
  const value = after.value.map((item, index) => {
    if (before.hashes?.[index] === after.hashes?.[index])
      return before.value[index];
    kept = false;
    return item;
  });
  if (
    kept &&
    before.seq === after.seq &&
    before.reads.length === after.reads.length &&
    before.reads.every((read, index) => read === after.reads[index])
  )
    return before;
  return { ...after, value: kept ? before.value : value };
}

/** Core's latest commit sequence per name, and how often everything was read
 * again. */
const latest = new Map<WorkspaceChange, number>();
let reloads = 0;
const listeners = new Set<() => void>();
const announce = () => listeners.forEach((listener) => listener());

/** The revision of what Core named as `reads`: a commit naming one of them,
 * or a reload, makes a new one. For a view that pages through Core's answer
 * itself and so holds it outside this cache (the course finder). */
export const useReadRevision = (reads: readonly WorkspaceChange[]) =>
  useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => void listeners.delete(listener);
    },
    () => [reloads, ...reads.map((name) => latest.get(name) ?? 0)].join(":"),
  );

/** Only a newer notice for a dependency can invalidate an answer. TanStack
 * keeps the read already in flight; freshAnswer checks what it covered. */
export function changesCommitted(
  changes: readonly WorkspaceChange[],
  seq: number,
) {
  const advanced = changes.filter((name) => seq > (latest.get(name) ?? -1));
  if (advanced.length) {
    for (const name of advanced) latest.set(name, seq);
    void queryClient.invalidateQueries(
      {
        predicate: (query) => {
          const answer = query.state.data as CoreAnswer<unknown> | undefined;
          return (
            !answer ||
            (answer.seq < seq &&
              answer.reads.some((name) => advanced.includes(name)))
          );
        },
      },
      { cancelRefetch: false },
    );
    announce();
  }
}

/** A reload or a new day starts a fresh read, including for a
 * cold query whose first answer hasn't arrived yet. */
export function everythingChanged() {
  void queryClient.cancelQueries();
  void queryClient.invalidateQueries();
  reloads += 1;
  announce();
}

/** Accept only an answer no older than a change it reads. The query
 * client's retry policy waits and reads again while the query is needed. */
export async function freshAnswer<T>(
  load: () => Promise<CoreAnswer<T>>,
  signal?: AbortSignal,
): Promise<CoreAnswer<T>> {
  signal?.throwIfAborted();
  const answer = await load();
  signal?.throwIfAborted();
  if (answer.reads.some((name) => answer.seq < (latest.get(name) ?? 0)))
    throw new SupersededAnswer();
  return answer;
}

/** Forget every answer and the sequence heard; a test starts afresh. */
export function resetQueries() {
  queryClient.clear();
  latest.clear();
}
