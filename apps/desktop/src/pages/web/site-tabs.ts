import type { SchoolSite } from "../../generated/persistence";

/** Sites under one name, opened from a drop-down like a bookmark folder. */
export type SiteGroup = { id: string; name: string; sites: SchoolSite[] };
/** One place in the tab row: a site, or a group of them. */
export type SiteTab = SchoolSite | SiteGroup;
/** Where a dragged tab lands on another one; `combine` is into a group. */
export type TabPlacement = "reorder-before" | "reorder-after" | "combine";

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
export const isDefaultLayout = (tabs: readonly SiteTab[]) =>
  tabs.length === defaultTabs.length &&
  tabs.every((tab, index) => tab === defaultTabs[index]);

/**
 * The saved row, repaired so every site has exactly one place: a site this
 * version dropped or that is listed twice goes, one it added joins the end,
 * and anything unreadable is the default row.
 */
export function readTabs(saved: string): SiteTab[] {
  let stored: unknown;
  try {
    stored = JSON.parse(saved);
  } catch {
    stored = undefined;
  }
  const missing = new Set<unknown>(defaultTabs);
  const take = (value: unknown): value is SchoolSite => missing.delete(value);
  const tabs = (Array.isArray(stored) ? stored : []).flatMap(
    (entry: unknown): SiteTab[] => {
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
    },
  );
  return [...tabs, ...defaultTabs.filter((site) => missing.has(site))];
}

/** Moves a tab or a group next to another, or a site into a group. */
export function placeTab(
  tabs: readonly SiteTab[],
  moved: string,
  placement: TabPlacement,
  target: string,
): SiteTab[] {
  const tab = tabs.find((entry) => tabKey(entry) === moved);
  if (!tab || moved === target) return [...tabs];
  return tabs.flatMap((entry) => {
    if (entry === tab) return [];
    if (tabKey(entry) !== target) return [entry];
    if (placement === "reorder-before") return [tab, entry];
    if (placement === "combine" && isGroup(entry) && !isGroup(tab))
      return [{ ...entry, sites: [...entry.sites, tab] }];
    return [entry, tab];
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
 * fit.
 */
export function tabsThatFit(
  { room, tabs, more, gap }: TabRowSizes,
  kept: readonly number[],
): number[] {
  const all = tabs.map((_, index) => index);
  const whole = tabs.reduce((sum, width) => sum + width + gap, -gap);
  if (whole <= room) return all;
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
