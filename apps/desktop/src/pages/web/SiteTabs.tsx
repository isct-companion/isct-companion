import { combine } from "@atlaskit/pragmatic-drag-and-drop/combine";
import {
  draggable,
  dropTargetForElements,
  monitorForElements,
} from "@atlaskit/pragmatic-drag-and-drop/element/adapter";
import {
  attachInstruction,
  extractInstruction,
} from "@atlaskit/pragmatic-drag-and-drop-hitbox/list-item";
import { ChevronDown, Folder } from "lucide-react";
import {
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useRef,
  useState,
  type MouseEvent,
  type ReactNode,
} from "react";
import { useLocalStorage } from "usehooks-ts";
import { notify } from "../../stores/notifications";
import { TextInput, UnstyledButton } from "@mantine/core";
import type { SchoolSite } from "../../generated/persistence";
import { t } from "../../i18n";
import { siteName } from "../../lib/school-sites";
import {
  popupNativeMenu,
  type NativeMenuEntry,
} from "../../platform/native-menu";
import {
  defaultLayout,
  groupTab,
  isDefaultLayout,
  isGroup,
  lastVisiblePlace,
  placeTab,
  putUnderMore,
  readTabs,
  renameGroup,
  showInRow,
  tabKey,
  tabSites,
  tabsThatFit,
  takeOut,
  ungroup,
  type SiteTab,
  type TabLayout,
  type TabPlacement,
  type TabRowSizes,
} from "./site-tabs";
import styles from "./web.module.scss";
import clsx from "clsx";

/** View state of this device, never synced, like the page's zoom. */
const LAYOUT = "isct-companion-school-site-tabs";
/** The More button among the places a tab can be dropped. */
const MORE = "more";

const showMenu = (entries: NativeMenuEntry[], below?: Element) =>
  void popupNativeMenu(entries, below).catch(notify.error);

/** Where the dragged tab would land now. */
type Drop = { target: string; placement: TabPlacement };

/**
 * The school sites as tabs in the window's top row, arranged by the person
 * as a browser's bookmarks bar is: tabs drag into any order, a group drops
 * its sites down, and the right-click menu groups and names them. More holds
 * what they drop on it, and what a narrow window has no room for, less the
 * current site.
 * Every menu is native, because the school page is a native view over any
 * HTML one. Mantine's OverflowList folds a plain list, not one that is also
 * dragged and keeps its current tab, so the row measures itself; a folded tab
 * stays laid out, unseen, to keep its width known.
 */
export function SiteTabs({
  site,
  choose,
}: {
  site: SchoolSite;
  choose: (site: SchoolSite) => void;
}) {
  const [layout, setLayout] = useLocalStorage<TabLayout>(
    LAYOUT,
    defaultLayout,
    { deserializer: readTabs },
  );
  const { row: tabs, more } = layout;
  const setTabs = (change: (now: SiteTab[]) => SiteTab[]) =>
    setLayout((now) => ({ ...now, row: change(now.row) }));
  /** The group whose name is being typed. */
  const [naming, setNaming] = useState<string>();
  /** The tab being dragged; More shows meanwhile, to drop it on. */
  const [dragged, setDragged] = useState<string>();
  const [drop, setDrop] = useState<Drop>();
  const row = useRef<HTMLElement>(null);
  const moreSlot = useRef<HTMLDivElement>(null);
  const sizes = useRowSizes(row, layout, naming);

  const keptIn = (list: readonly SiteTab[]) =>
    list.flatMap((tab, index) =>
      tabSites(tab).includes(site) || [naming, dragged].includes(tabKey(tab))
        ? [index]
        : [],
    );
  const moreStays = more.length > 0 || Boolean(dragged);
  const shown = sizes
    ? tabsThatFit(
        { ...sizes, tabs: sizes.tabs.slice(0, tabs.length) },
        keptIn(tabs),
        moreStays,
      )
    : tabs.map((_, index) => index);
  const underMore = [
    ...tabs.filter((_, index) => !shown.includes(index)),
    ...more,
  ];

  /** The innermost target under the pointer; past the last tab, its end. */
  const landing = useEffectEvent(
    (
      moved: unknown,
      targets: { data: Record<string | symbol, unknown> }[],
    ): Drop | undefined => {
      const over = targets[0];
      if (!over) return undefined;
      const last = tabs[shown.at(-1) ?? -1];
      const target = over.data.tab ?? (last && tabKey(last));
      if (typeof target !== "string" || target === moved) return undefined;
      if (target === MORE) return { target, placement: "combine" };
      const placement =
        extractInstruction(over.data)?.operation ?? "reorder-after";
      return { target, placement };
    },
  );
  const land = useEffectEvent((moved: string, { target, placement }: Drop) => {
    if (target === MORE) setLayout((now) => putUnderMore(now, moved));
    else setTabs((now) => placeTab(now, moved, placement, target));
  });
  useEffect(() => {
    const element = row.current;
    const more = moreSlot.current;
    if (!element || !more) return;
    return combine(
      dropTargetForElements({ element }),
      dropTargetForElements({ element: more, getData: () => ({ tab: MORE }) }),
      monitorForElements({
        canMonitor: ({ source }) => element.contains(source.element),
        onDragStart: ({ source }) => setDragged(String(source.data.tab)),
        onDrag: ({ source, location }) => {
          const next = landing(source.data.tab, location.current.dropTargets);
          setDrop((now) =>
            now?.target === next?.target && now?.placement === next?.placement
              ? now
              : next,
          );
        },
        onDrop: ({ source, location }) => {
          setDragged(undefined);
          setDrop(undefined);
          const moved = source.data.tab;
          const to = landing(moved, location.current.dropTargets);
          if (to && typeof moved === "string") land(moved, to);
        },
      }),
    );
  }, []);

  const siteEntry = (key: SchoolSite): NativeMenuEntry => ({
    kind: "action",
    text: t(siteName[key]),
    checked: key === site,
    run: () => choose(key),
  });

  const newGroup = (key: SchoolSite) => {
    const id = crypto.randomUUID();
    const name = t("web.tabs.newGroupName");
    setTabs((now) => groupTab(now, key, { id, name }));
    setNaming(id);
  };

  const restoring = (): NativeMenuEntry[] =>
    isDefaultLayout(layout)
      ? []
      : [
          {
            kind: "action",
            text: t("web.tabs.restoreDefault"),
            run: () => setLayout(defaultLayout()),
          },
        ];

  const arrange = (event: MouseEvent, tab: SiteTab) => {
    event.preventDefault();
    const key = tabKey(tab);
    const index = tabs.indexOf(tab);
    const action = (
      text: string,
      change: (now: SiteTab[]) => SiteTab[],
    ): NativeMenuEntry => ({
      kind: "action",
      text,
      run: () => setTabs(change),
    });
    const before = tabs[index - 1];
    const after = tabs[index + 1];
    const groups = tabs.filter(isGroup);
    const grouping: NativeMenuEntry[] = isGroup(tab)
      ? [
          {
            kind: "action",
            text: t("web.tabs.rename"),
            run: () => setNaming(key),
          },
          {
            kind: "menu",
            text: t("web.tabs.takeOut"),
            entries: tab.sites.map((entry) =>
              action(t(siteName[entry]), (now) => takeOut(now, entry)),
            ),
          },
          action(t("web.tabs.ungroup"), (now) => ungroup(now, key)),
        ]
      : [
          {
            kind: "action",
            text: t("web.tabs.newGroup"),
            run: () => newGroup(tab),
          },
        ];
    if (!isGroup(tab) && groups.length)
      grouping.push({
        kind: "menu",
        text: t("web.tabs.moveToGroup"),
        entries: groups.map((group) =>
          action(group.name, (now) => placeTab(now, key, "combine", group.id)),
        ),
      });
    const moving: NativeMenuEntry[] = [];
    if (before)
      moving.push(
        action(t("web.tabs.moveLeft"), (now) =>
          placeTab(now, key, "reorder-before", tabKey(before)),
        ),
      );
    if (after)
      moving.push(
        action(t("web.tabs.moveRight"), (now) =>
          placeTab(now, key, "reorder-after", tabKey(after)),
        ),
      );
    moving.push({
      kind: "action",
      text: t("web.tabs.moveToMore"),
      run: () => setLayout((now) => putUnderMore(now, key)),
    });
    showMenu(
      [grouping, moving, restoring()]
        .filter((section) => section.length > 0)
        .flatMap((section, at): NativeMenuEntry[] =>
          at > 0 ? [{ kind: "separator" }, ...section] : section,
        ),
    );
  };

  /** To the last place in the row that is on screen, so it does not come back
   * here at once. */
  const bringBack = (tab: SiteTab) => {
    const key = tabKey(tab);
    const all = [...tabs, ...more];
    const others = tabs.filter((entry) => tabKey(entry) !== key);
    const widthOf = (entry: SiteTab) => sizes?.tabs[all.indexOf(entry)] ?? 0;
    const at = sizes
      ? lastVisiblePlace(
          { ...sizes, tabs: others.map(widthOf) },
          widthOf(tab),
          keptIn(others),
          more.some((entry) => tabKey(entry) !== key),
        )
      : others.length;
    setLayout((now) => showInRow(now, key, at));
  };
  const nameOf = (tab: SiteTab) => (isGroup(tab) ? tab.name : t(siteName[tab]));
  // Its native menu gives nothing to drag, so the way back is an entry in it.
  const openMore = (event: MouseEvent<HTMLElement>) => {
    event.preventDefault();
    showMenu(
      [
        ...underMore.map((tab): NativeMenuEntry =>
          isGroup(tab)
            ? {
                kind: "menu",
                text: tab.name,
                entries: tab.sites.map(siteEntry),
              }
            : siteEntry(tab),
        ),
        { kind: "separator" },
        {
          kind: "menu",
          text: t("web.tabs.showInRow"),
          entries: underMore.map((tab) => ({
            kind: "action",
            text: nameOf(tab),
            run: () => bringBack(tab),
          })),
        },
        ...restoring(),
      ],
      event.currentTarget,
    );
  };
  // Put away, the current site is named here, as an open group names it.
  const currentPutAway = more.some((tab) => tabSites(tab).includes(site));
  const moreLabel = currentPutAway
    ? `${t("web.more")} · ${t(siteName[site])}`
    : t("web.more");

  const content = (tab: SiteTab) => {
    if (!isGroup(tab)) {
      const name = t(siteName[tab]);
      return (
        <UnstyledButton
          className={clsx(
            site === tab ? [styles.webTab, styles.active] : styles.webTab,
          )}
          aria-current={site === tab ? "page" : undefined}
          title={name}
          onClick={() => choose(tab)}
          onContextMenu={(event) => arrange(event, tab)}
        >
          <span>{name}</span>
        </UnstyledButton>
      );
    }
    if (naming === tab.id)
      return (
        <GroupNameInput
          name={tab.name}
          done={(name) => {
            setNaming(undefined);
            if (name) setTabs((now) => renameGroup(now, tab.id, name));
          }}
        />
      );
    // The group with the current site names it too: the row always says
    // where the person is.
    const holdsCurrent = tab.sites.includes(site);
    const label = holdsCurrent
      ? `${tab.name} · ${t(siteName[site])}`
      : tab.name;
    return (
      <UnstyledButton
        className={clsx(
          holdsCurrent
            ? [styles.webTab, styles.group, styles.active]
            : [styles.webTab, styles.group],
        )}
        aria-current={holdsCurrent ? "page" : undefined}
        aria-haspopup="menu"
        title={label}
        onClick={(event) =>
          showMenu(tab.sites.map(siteEntry), event.currentTarget)
        }
        onContextMenu={(event) => arrange(event, tab)}
      >
        <Folder aria-hidden="true" />
        <span>{label}</span>
        <ChevronDown aria-hidden="true" />
      </UnstyledButton>
    );
  };

  return (
    <nav
      className={styles.webTabs}
      aria-label={t("web.schoolServices")}
      ref={row}
    >
      {[...tabs, ...more].map((tab, index) => {
        const key = tabKey(tab);
        return (
          <TabSlot
            key={key}
            tab={key}
            group={isGroup(tab)}
            fixed={naming === key}
            folded={!shown.includes(index)}
            drop={drop?.target === key ? drop.placement : undefined}
          >
            {content(tab)}
          </TabSlot>
        );
      })}
      <div
        ref={moreSlot}
        className={styles.webTabSlot}
        data-folded={underMore.length || dragged ? undefined : ""}
        data-drop={drop?.target === MORE ? drop.placement : undefined}
      >
        <UnstyledButton
          className={clsx(
            styles.webTab,
            currentPutAway && [styles.group, styles.active],
          )}
          aria-current={currentPutAway ? "page" : undefined}
          aria-haspopup="menu"
          title={moreLabel}
          onClick={openMore}
          onContextMenu={openMore}
        >
          <span>{moreLabel}</span>
          <ChevronDown aria-hidden="true" />
        </UnstyledButton>
      </div>
    </nav>
  );
}

/** A tab's place in the row: what a drag picks up and drops on. */
function TabSlot({
  tab,
  group,
  fixed,
  folded,
  drop,
  children,
}: {
  tab: string;
  group: boolean;
  /** Not draggable while its name is typed: a drag there selects text. */
  fixed: boolean;
  folded: boolean;
  drop: TabPlacement | undefined;
  children: ReactNode;
}) {
  const slot = useRef<HTMLDivElement>(null);
  const [dragging, setDragging] = useState(false);
  useEffect(() => {
    const element = slot.current;
    if (!element || fixed) return;
    return combine(
      draggable({
        element,
        getInitialData: () => ({ tab, group }),
        onDragStart: () => setDragging(true),
        onDrop: () => setDragging(false),
      }),
      dropTargetForElements({
        element,
        getData: ({ input, source }) =>
          attachInstruction(
            { tab },
            {
              element,
              input,
              axis: "horizontal",
              operations: {
                "reorder-before": "available",
                "reorder-after": "available",
                combine:
                  group && !source.data.group ? "available" : "not-available",
              },
            },
          ),
      }),
    );
  }, [tab, group, fixed]);
  return (
    <div
      className={styles.webTabSlot}
      ref={slot}
      data-folded={folded ? "" : undefined}
      data-dragging={dragging ? "" : undefined}
      data-drop={drop}
    >
      {children}
    </div>
  );
}

/** A group's name typed in its place in the row: Enter or leaving keeps it,
 * Escape or an empty name keeps the old one. */
function GroupNameInput({
  name,
  done,
}: {
  name: string;
  done: (name?: string) => void;
}) {
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    input.current?.focus();
    input.current?.select();
  }, []);
  return (
    <TextInput
      ref={input}
      size="xs"
      className={styles.webTabName}
      aria-label={t("web.tabs.groupName")}
      defaultValue={name}
      maxLength={40}
      onBlur={(event) => done(event.currentTarget.value.trim())}
      onKeyDown={(event) => {
        // The Enter that accepts a Japanese or Chinese conversion is not
        // the one that ends the name.
        if (event.nativeEvent.isComposing) return;
        if (event.key === "Enter") event.currentTarget.blur();
        if (event.key === "Escape") done();
      }}
    />
  );
}

/** The row's widths, measured again when it, a tab, the text size or the
 * language changes. */
function useRowSizes(
  row: React.RefObject<HTMLElement | null>,
  layout: TabLayout,
  naming: string | undefined,
) {
  const [sizes, setSizes] = useState<TabRowSizes>();
  useLayoutEffect(() => {
    const element = row.current;
    if (!element) return;
    const slots = [...element.children];
    const measure = () => {
      // A kept page that is not shown has no width to fit into.
      if (!element.clientWidth) return;
      const widths = slots.map((slot) => slot.getBoundingClientRect().width);
      setSizes({
        room: element.clientWidth,
        tabs: widths.slice(0, -1),
        more: widths.at(-1) ?? 0,
        gap: parseFloat(getComputedStyle(element).columnGap) || 0,
      });
    };
    measure();
    const observer = new ResizeObserver(measure);
    for (const target of [element, ...slots]) observer.observe(target);
    return () => observer.disconnect();
  }, [row, layout, naming]);
  return sizes;
}
