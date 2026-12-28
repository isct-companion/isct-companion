import { errorText } from "../../lib/error-text";
import { useEffect, useReducer, useRef } from "react";

import { desktopBridge } from "../../platform/native";
import {
  finderQuery,
  type FinderAction,
  type FinderPage,
  type FinderRowView,
} from "../../platform/finder-query";
import { viewRevision } from "../../platform/view-query";
import { useWorkspace } from "../../store/useWorkspace";

const PAGE = 100;
/** Core's largest page; a refresh keeps at most this many loaded rows. */
const MOST = 1000;

/**
 * The finder's one owner, shared by the timetable (slot highlight, placed
 * codes) and the search panel. One state of (quarter, keys, input,
 * unavailable shown) is one Core request: typing is latest-wins, actions
 * (commit, time toggle, paste) run in order so each starts from the keys
 * Core returned for the previous one, and a key replacement drops the
 * actions still in flight. Another quarter searches the same conditions
 * there: Core's "curr" is whichever quarter is on screen.
 */
export type Finder = {
  /** Core's keys for the current conditions. */
  keys: string[];
  /** Conditions committed here and not yet confirmed by Core. */
  pending: string[];
  input: string;
  /** The latest page for the current conditions. */
  page?: FinderPage;
  /** The shown page was searched for another quarter; the new one's is on
   * its way. */
  stale: boolean;
  /** Its rows and the pages loaded after it. */
  rows: FinderRowView[];
  /** Core's answer for the class open in the syllabus panel, with every
   * page of this quarter: its row as it stands now, in the results or not,
   * or none when the year's timetable has no such class. */
  opened?: { id: string; row: FinderRowView | null };
  error?: string;
  /** Timetable slots of the time conditions, with local toggles applied. */
  slots: Set<string>;
  placedOfferingIds: Set<string>;
  includeIneligible: boolean;
  /** The request number of the shown page; later requests have larger ones. */
  shown: number;
  /** The number of the latest request sent. */
  issued(): number;
  type(value: string, query?: boolean): void;
  commit(key: string): void;
  toggleTime(key: string, append: boolean, slot?: string): void;
  replace(update: string[] | ((current: string[]) => string[])): void;
  paste(text: string): Promise<FinderPage | undefined>;
  showIneligible(show: boolean): void;
  loadMore(): void;
};

type State = {
  identity: string;
  /** Core has named the keys a search starts from (`keys` holds them, or
   * what the person made of them since). */
  known: boolean;
  keys: string[];
  pending: string[];
  input: string;
  includeIneligible: boolean;
  page?: FinderPage;
  /** The quarter the shown page was searched for. */
  pageTerm?: string;
  /** The class the shown page was asked about (`opened`). */
  pageOpened?: string;
  rows: FinderRowView[];
  shown: number;
  /** Requests sent; a response that is not the latest is dropped. */
  sent: number;
  /** Bumped by a key replacement or a new session; older actions are void. */
  generation: number;
  actions: number;
  tail: Promise<unknown>;
  /** A search waiting for the actions in flight. */
  searchAfter: boolean;
  /** A search asked for while the finder was off, sent once it is on. */
  searchWhenEnabled: boolean;
  /** The input of the last search sent, so a repeat is not sent again. */
  searched?: string;
  loadingMore: boolean;
  error?: string;
  slots: Set<string> | null;
};

export function useFinder({
  year,
  term,
  session,
  enabled,
  defaultKeys,
  opened,
}: {
  year: number;
  term: string;
  /** The class open in the syllabus panel, which Core answers for. */
  opened?: string;
  /** A new session (a route visit) starts with no input or page. */
  session: string;
  enabled: boolean;
  /** The keys Core starts a search from; none while its view is still
   * being read. */
  defaultKeys: string[] | undefined;
}): Finder {
  const [, render] = useReducer((count: number) => count + 1, 0);
  const live = useRef({ year, term, enabled, opened });
  live.current = { year, term, enabled, opened };
  const state = useRef<State>(undefined as unknown as State);
  if (!state.current || state.current.identity !== session) {
    const previous = state.current;
    // Old closures still own the previous object and its action queue.
    // Invalidate that object before switching, so queued actions cannot run
    // with the new term from live.current and the old session's keys.
    if (previous) previous.generation += 1;
    state.current = {
      identity: session,
      // A new session keeps the conditions of the one before.
      known: previous ? previous.known : defaultKeys !== undefined,
      keys: previous ? previous.keys : [...(defaultKeys ?? [])],
      pending: [],
      input: "",
      includeIneligible: false,
      rows: [],
      shown: previous?.sent ?? 0,
      sent: previous?.sent ?? 0,
      generation: (previous?.generation ?? 0) + 1,
      actions: 0,
      tail: Promise.resolve(),
      searchAfter: false,
      searchWhenEnabled: false,
      loadingMore: false,
      slots: null,
    };
  }
  const s = state.current;
  const started = useRef<string | null>(null);

  const request = (limit = PAGE) => ({
    year: live.current.year,
    term: live.current.term,
    keys: s.keys,
    input: s.input,
    includeIneligible: s.includeIneligible,
    opened: live.current.opened,
    offset: 0,
    limit,
  });
  const show = (
    page: FinderPage,
    sent: number,
    input: string,
    asked: { term: string; opened?: string },
  ) => {
    s.page = page;
    s.pageTerm = asked.term;
    s.pageOpened = asked.opened;
    s.rows = page.rows;
    s.shown = sent;
    s.error = undefined;
    if (!s.actions) s.slots = null;
    render();
    // A word typed with a trailing space becomes its condition.
    if (page.commitKey && input === s.input && /\s$/.test(input))
      commit(page.commitKey);
  };
  const fail = (reason: unknown) => {
    s.error = errorText(reason);
    render();
  };
  function search(limit = PAGE) {
    s.searchWhenEnabled = !live.current.enabled;
    if (s.searchWhenEnabled) return;
    if (s.actions) {
      s.searchAfter = true;
      return;
    }
    const sent = ++s.sent;
    const generation = s.generation;
    const input = s.input;
    s.searched = input;
    render();
    const asked = request(limit);
    finderQuery(asked).then(
      (page) => {
        if (sent === s.sent && generation === s.generation)
          show(page, sent, input, asked);
      },
      (reason) => {
        if (sent === s.sent && generation === s.generation) fail(reason);
      },
    );
  }
  function act(action: FinderAction): Promise<FinderPage | undefined> {
    const generation = s.generation;
    s.actions += 1;
    render();
    const run = s.tail.then(async () => {
      if (generation !== s.generation) return undefined;
      const sent = ++s.sent;
      const input = s.input;
      s.searched = input;
      const asked = request();
      const page = await finderQuery({ ...asked, action });
      if (generation !== s.generation) return undefined;
      s.keys = page.keys;
      if (sent === s.sent) show(page, sent, input, asked);
      return page;
    });
    s.tail = run.catch(() => undefined);
    void run
      .catch((reason) => {
        if (generation === s.generation) s.error = errorText(reason);
      })
      .finally(() => {
        if (generation !== s.generation) return;
        s.actions -= 1;
        if (s.actions) return;
        s.pending = [];
        s.slots = null;
        if (s.searchAfter) {
          s.searchAfter = false;
          search();
        }
        render();
      });
    return run;
  }
  /** New keys, with the actions in flight dropped. */
  function replace(update: string[] | ((current: string[]) => string[])) {
    s.keys = typeof update === "function" ? update(s.keys) : update;
    s.generation += 1;
    s.actions = 0;
    s.tail = Promise.resolve();
    s.pending = [];
    s.slots = null;
    s.searchAfter = false;
    search();
    render();
  }
  function commit(key: string) {
    s.input = "";
    s.pending = [...s.pending, key];
    act({ kind: "commit", key }).catch(() => undefined);
  }

  // The first session starts from Core's keys once its view names them;
  // after that the keys are the person's.
  useEffect(() => {
    if (!defaultKeys || s.known) return;
    s.known = true;
    s.keys = [...defaultKeys];
    render();
  }, [defaultKeys]); // eslint-disable-line react-hooks/exhaustive-deps

  // Another quarter on screen searches the same conditions there; the text
  // typed and the page shown stay until the new one answers.
  useEffect(() => {
    if (started.current === session) search();
  }, [term]); // eslint-disable-line react-hooks/exhaustive-deps

  // A new session searches once it is enabled and its keys are known; an
  // action may have started it. A search asked for while the finder was off
  // (another quarter's view being read) is sent once it is on again.
  const ready = s.known;
  useEffect(() => {
    if (!enabled || !ready) return;
    if (started.current !== session) {
      started.current = session;
      if (s.sent === s.shown && !s.actions) search();
    } else if (s.searchWhenEnabled) search();
  }, [enabled, ready, session]); // eslint-disable-line react-hooks/exhaustive-deps

  // Committed records the finder reads, or a change to the shown year's
  // catalog, refresh the current page with as many rows as are loaded.
  // Core sends a download's commits at most every 250 ms, so its results
  // appear department by department.
  const refresh = useRef(() => {});
  refresh.current = () => {
    if (started.current === session)
      search(Math.min(MOST, Math.max(PAGE, s.rows.length)));
  };
  // What the shown page read besides the catalog, as Core names it.
  const reads = s.page?.reads ?? [];
  const revision = useWorkspace((snapshot) =>
    viewRevision(snapshot.viewRevisions, reads),
  );
  // The first page names its reads; that is not a change to refresh for.
  const readsKey = reads.join(",");
  const refreshed = useRef({ readsKey, revision });
  useEffect(() => {
    const last = refreshed.current;
    refreshed.current = { readsKey, revision };
    if (last.readsKey === readsKey && last.revision !== revision)
      refresh.current();
  }, [readsKey, revision]);
  // A class opened in the syllabus panel is asked about with the page.
  useEffect(() => {
    if (opened) refresh.current();
  }, [opened]);
  useEffect(
    () =>
      desktopBridge?.onCatalogChanged?.((changed) => {
        // A quarter not published yet is planned from an earlier year's
        // catalog, which Core picks from what is stored.
        if (changed.year <= live.current.year) refresh.current();
      }),
    [],
  );

  const slots = s.slots ?? new Set(s.page?.activeSlots ?? []);
  const stale = s.page !== undefined && s.pageTerm !== term;
  return {
    keys: s.keys,
    pending: s.pending,
    input: s.input,
    page: s.page,
    stale,
    rows: s.rows,
    opened:
      s.page && s.pageOpened && !stale
        ? { id: s.pageOpened, row: s.page.opened }
        : undefined,
    error: s.error,
    slots,
    placedOfferingIds: new Set(s.page?.placedOfferingIds ?? []),
    includeIneligible: s.includeIneligible,
    shown: s.shown,
    issued: () => s.sent,
    type(value, query = true) {
      s.input = value;
      render();
      if (query && value !== s.searched) search();
    },
    commit,
    toggleTime(key, append, slot) {
      if (slot) {
        const next = new Set(slots);
        if (next.has(slot)) next.delete(slot);
        else {
          if (!append) next.clear();
          next.add(slot);
        }
        s.slots = next;
      }
      // A failure is shown as the finder's error.
      act({ kind: "toggleTime", key, append }).catch(() => undefined);
    },
    replace,
    paste: (text) => act({ kind: "paste", text }),
    showIneligible(show) {
      s.includeIneligible = show;
      search();
    },
    loadMore() {
      const page = s.page;
      if (
        !page ||
        s.loadingMore ||
        s.sent !== s.shown ||
        s.input !== s.searched ||
        s.rows.length >= page.total
      )
        return;
      const sent = s.sent;
      const generation = s.generation;
      s.loadingMore = true;
      void finderQuery({ ...request(), offset: s.rows.length })
        .then(
          (more) => {
            if (sent !== s.sent || generation !== s.generation) return;
            s.rows = [...s.rows, ...more.rows];
          },
          (reason) => {
            if (sent === s.sent) s.error = errorText(reason);
          },
        )
        .finally(() => {
          s.loadingMore = false;
          render();
        });
    },
  };
}
