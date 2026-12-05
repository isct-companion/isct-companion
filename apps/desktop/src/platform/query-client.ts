import { QueryClient } from "@tanstack/react-query";
import type { WorkspaceChange } from "../generated/persistence";

import { getDesktopBridge } from "./desktop-bridge";

function waitForRetry(attempt: number, signal?: AbortSignal): Promise<void> {
  return new Promise((resolve, reject) => {
    signal?.throwIfAborted();
    const wait = getDesktopBridge()?.subscribeDeadline;
    if (!wait) throw new Error("Core scheduler unavailable.");
    const cancel = wait(
      { retry: { firstMs: 50, factor: 2, maxMs: 250, attempt } },
      () => finish(resolve),
      () =>
        finish(() => reject(new Error("Could not schedule a query retry."))),
    );
    function abort() {
      cancel();
      reject(signal?.reason);
    }
    function finish(done: () => void) {
      signal?.removeEventListener("abort", abort);
      done();
    }
    signal?.addEventListener("abort", abort, { once: true });
  });
}

/**
 * The one cache of Core's answers (`approach/frontend-query-cache`). Core
 * decides when an answer is stale, so nothing here goes stale by time:
 *
 * 1. each answer names the changes it read; a commit or `workspace-changed`
 *    naming one of them invalidates it;
 * 2. each answer carries Core's commit sequence read before its data; one
 *    older than a change it reads is fetched again;
 * 3. a reload (startup, a lost race, an import) or the window coming back
 *    refetches every query;
 * 4. no answer is copied elsewhere, and nothing is updated optimistically.
 */
export const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      staleTime: Infinity,
      gcTime: 5 * 60_000,
      retry: false,
      refetchOnWindowFocus: false,
      refetchOnReconnect: false,
    },
  },
});

/** What a cached answer holds besides its value. */
export type CoreAnswer<T> = {
  value: T;
  reads: readonly WorkspaceChange[];
  seq: number;
};

const latest = new Map<WorkspaceChange, number>();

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
  }
}

/** A missed event or a resumed clock starts a fresh read, including for a
 * cold query whose first answer hasn't arrived yet. */
export function everythingChanged() {
  void queryClient.cancelQueries();
  void queryClient.invalidateQueries();
}

/** A commit that overtook this read invalidates its answer. The query owns
 * the retry wait, so a view disappearing cancels its Core deadline too. */
export async function freshAnswer<T>(
  load: () => Promise<CoreAnswer<T>>,
  signal?: AbortSignal,
  wait = waitForRetry,
): Promise<CoreAnswer<T>> {
  for (let attempt = 0; ; attempt++) {
    signal?.throwIfAborted();
    const answer = await load();
    signal?.throwIfAborted();
    if (answer.reads.every((name) => answer.seq >= (latest.get(name) ?? 0)))
      return answer;
    await wait(attempt, signal);
  }
}

/** Forget every answer and the sequence heard; a test starts afresh. */
export function resetQueries() {
  queryClient.clear();
  latest.clear();
}
