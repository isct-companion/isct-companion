import type { Operation } from "@atlaskit/pragmatic-drag-and-drop-hitbox/list-item";
import { reorderWithEdge } from "@atlaskit/pragmatic-drag-and-drop-hitbox/util/reorder-with-edge";
import type { SchoolSite } from "../../generated/persistence";

/** Sites under one name, opened from a drop-down like a bookmark folder. */
export type SiteGroup = { id: string; name: string; sites: SchoolSite[] };
/** One place in the tab row: a site, or a group of them. */
export type SiteTab = SchoolSite | SiteGroup;
/** The row in order, and what the person put away under More. */
export type TabLayout = { row: SiteTab[]; more: SiteTab[] };

/** The row before anyone arranges it: the sites students open most first. */
export const defaultTabs: readonly SchoolSite[] = [
  "science-lms",
  "kyomu",
  "science-portal",
  "tokyo-portal",
  "tokyo-mail",
  "syllabus",
  "study-guide",
  "library",
  "tsubame",
];

export const tabKey = (tab: SiteTab) =>
  typeof tab === "string" ? tab : tab.id;
export const tabSites = (tab: SiteTab) =>
  typeof tab === "string" ? [tab] : tab.sites;
export const isGroup = (tab: SiteTab): tab is SiteGroup =>
  typeof tab !== "string";
export const defaultLayout = (): TabLayout => ({
  row: [...defaultTabs],
  more: [],
});
export const isDefaultLayout = ({ row, more }: TabLayout) =>
  !more.length &&
  row.length === defaultTabs.length &&
  row.every((tab, index) => tab === defaultTabs[index]);

/**
 * The saved layout, repaired so every site has exactly one place: a site this
 * version dropped or that is listed twice goes, one it added joins the row's
 * end, and anything unreadable is the default. A list alone is a row saved
 * before More could be arranged.
 */
export function readTabs(saved = ""): TabLayout {
  let stored: unknown;
  try {
    stored = JSON.parse(saved);
  } catch {
    stored = undefined;
  }
  const missing = new Set<unknown>(defaultTabs);
  const take = (value: unknown): value is SchoolSite => missing.delete(value);
  const read = (list: unknown): SiteTab[] =>
    (Array.isArray(list) ? list : []).flatMap((entry: unknown): SiteTab[] => {
      if (typeof entry === "string") return take(entry) ? [entry] : [];
      const { id, name, sites } = (entry ?? {}) as Partial<
        Record<keyof SiteGroup, unknown>
      >;
      if (
        typeof id !== "string" ||
        typeof name !== "string" ||
        !Array.isArray(sites)
      )
        return [];
      const kept = sites.filter(take);
      return kept.length ? [{ id, name, sites: kept }] : [];
    });
  const parts: Partial<Record<keyof TabLayout, unknown>> = Array.isArray(stored)
    ? { row: stored }
    : (stored ?? {});
  const row = read(parts.row);
  const more = read(parts.more);
  return {
    row: [...row, ...defaultTabs.filter((site) => missing.has(site))],
    more,
  };
}

/** Puts a tab or a group of the row away under More, after what is there. */
export const putUnderMore = (
  { row, more }: TabLayout,
  key: string,
): TabLayout => ({
  row: row.filter((tab) => tabKey(tab) !== key),
  more: [...more, ...row.filter((tab) => tabKey(tab) === key)],
});

/** Brings a tab from under More to a place in the row, whether it was put
 * away or had no room. */
export function showInRow(
  { row, more }: TabLayout,
  key: string,
  at: number,
): TabLayout {
  const others = (tabs: SiteTab[]) => tabs.filter((tab) => tabKey(tab) !== key);
  const tab = [...row, ...more].filter((entry) => tabKey(entry) === key);
  return { row: others(row).toSpliced(at, 0, ...tab), more: others(more) };
}

/** Moves a tab or a group next to another, or a site into a group. */
export function placeTab(
  tabs: readonly SiteTab[],
  moved: string,
  placement: Operation,
  target: string,
): SiteTab[] {
  const startIndex = tabs.findIndex((entry) => tabKey(entry) === moved);
  const tab = tabs[startIndex];
  if (!tab || moved === target) return [...tabs];
  const indexOfTarget = tabs.findIndex((entry) => tabKey(entry) === target);
  const group = tabs[indexOfTarget];
  if (placement === "combine" && group && isGroup(group) && !isGroup(tab))
    return tabs
      .with(indexOfTarget, { ...group, sites: [...group.sites, tab] })
      .toSpliced(startIndex, 1);
  return reorderWithEdge({
    list: [...tabs],
    startIndex,
    indexOfTarget,
    closestEdgeOfTarget: placement === "reorder-before" ? "left" : "right",
    axis: "horizontal",
  });
}

/** Turns a site's tab into a group that holds it, in the same place. */
export const groupTab = (
  tabs: readonly SiteTab[],
  site: SchoolSite,
  group: Omit<SiteGroup, "sites">,
): SiteTab[] =>
  tabs.map((tab) => (tab === site ? { ...group, sites: [site] } : tab));

export const renameGroup = (
  tabs: readonly SiteTab[],
  id: string,
  name: string,
): SiteTab[] =>
  tabs.map((tab) => (isGroup(tab) && tab.id === id ? { ...tab, name } : tab));

/** Puts a group's sites back in the row where the group was. */
export const ungroup = (tabs: readonly SiteTab[], id: string): SiteTab[] =>
  tabs.flatMap((tab) => (tabKey(tab) === id ? tabSites(tab) : [tab]));

/** Moves a site from its group to right after it; an emptied group goes. */
export const takeOut = (
  tabs: readonly SiteTab[],
  site: SchoolSite,
): SiteTab[] =>
  tabs.flatMap((tab) => {
    if (!isGroup(tab) || !tab.sites.includes(site)) return [tab];
    const sites = tab.sites.filter((entry) => entry !== site);
    return sites.length ? [{ ...tab, sites }, site] : [site];
  });

/** What the tab row measures: its own width, each tab's, the More button's
 * and the gap between them, in px. */
export type TabRowSizes = {
  room: number;
  tabs: readonly number[];
  more: number;
  gap: number;
};

/**
 * The tabs the row has room for, by index and in order; the others go in its
 * More menu. The `kept` ones (the current site, a group being named) stay
 * whatever the room, and a shorter tab never jumps ahead of one that did not
 * fit. `always` is a More button that shows whatever the room.
 */
export function tabsThatFit(
  { room, tabs, more, gap }: TabRowSizes,
  kept: readonly number[],
  always = false,
): number[] {
  const all = tabs.map((_, index) => index);
  const whole = tabs.reduce((sum, width) => sum + width + gap, -gap);
  if (!always && whole <= room) return all;
  let left = kept.reduce(
    (rest, index) => rest - (tabs[index] ?? 0) - gap,
    room - more,
  );
  let full = false;
  return all.filter((index) => {
    if (kept.includes(index)) return true;
    left -= (tabs[index] ?? 0) + gap;
    full ||= left < 0;
    return !full;
  });
}

/** The last place in the row where one more tab of this width is on screen. */
export function lastVisiblePlace(
  sizes: TabRowSizes,
  width: number,
  kept: readonly number[],
  always: boolean,
): number {
  const shows = (at: number) =>
    tabsThatFit(
      { ...sizes, tabs: sizes.tabs.toSpliced(at, 0, width) },
      kept.map((index) => (index < at ? index : index + 1)),
      always,
    ).includes(at);
  let at = sizes.tabs.length;
  while (at > 0 && !shows(at)) at--;
  return at;
}
