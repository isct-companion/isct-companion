import type { ReactElement, ReactNode } from "react";
import {
  BookOpen,
  CalendarDays,
  ClipboardPen,
  Globe,
  House,
  Info,
  SlidersHorizontal,
  Wrench,
} from "lucide-react";
import { NavLink, Tooltip } from "@mantine/core";
import { t } from "../i18n";
import type { Page } from "../lib/route-contract";
import { railPageOrder, shortcutHint } from "../lib/shortcuts";
import { availableTools } from "../platform/available-tools";
import type { Platform } from "../platform/capabilities";
import { nativeOs } from "../platform/desktop-bridge";
import { desktopBridge } from "../platform/native";
import styles from "./app-rail.module.scss";

/** The rail pages this build shows. */
export const railPagesFor = (platform: Platform) =>
  railPageOrder.filter(
    (p) =>
      (p !== "tools" || availableTools(platform).length > 0) &&
      (p !== "pastExams" || desktopBridge !== undefined),
  );

// Home orients (today and the week); Lectures is where a course is studied.
const icons: Record<Page, ReactElement> = {
  timetable: <CalendarDays aria-hidden strokeWidth={1.75} />,
  home: <House aria-hidden strokeWidth={1.75} />,
  lectures: <BookOpen aria-hidden strokeWidth={1.75} />,
  web: <Globe aria-hidden strokeWidth={1.75} />,
  tools: <Wrench aria-hidden strokeWidth={1.75} />,
  pastExams: <ClipboardPen aria-hidden strokeWidth={1.75} />,
  settings: <SlidersHorizontal aria-hidden strokeWidth={1.75} />,
  about: <Info aria-hidden strokeWidth={1.75} />,
};

/** The window's left rail: the pages, then Settings, About and `children`. */
export function AppRail({
  page,
  platform,
  navigation,
  open,
  setLecturesHovered,
  children,
}: {
  page: Page;
  platform: Platform;
  /** What each page is called. */
  navigation: Record<Page, string>;
  open: (page: Page) => void;
  setLecturesHovered: (hovered: boolean) => void;
  children: ReactNode;
}) {
  return (
    <aside className={styles.rail}>
      <nav aria-label={t("app.pages")}>
        {railPagesFor(platform).map((p) => (
          <Tooltip
            key={p}
            position="right"
            label={`${navigation[p]} (${shortcutHint(p, nativeOs())})`}
          >
            <NavLink
              component="button"
              className={styles.railLink}
              color="accent"
              active={page === p}
              aria-current={page === p ? "page" : undefined}
              label={navigation[p]}
              leftSection={icons[p]}
              onClick={() => open(p)}
              onPointerEnter={
                p === "lectures" ? () => setLecturesHovered(true) : undefined
              }
              onPointerLeave={
                p === "lectures" ? () => setLecturesHovered(false) : undefined
              }
              onFocus={
                p === "lectures" ? () => setLecturesHovered(true) : undefined
              }
              onBlur={
                p === "lectures" ? () => setLecturesHovered(false) : undefined
              }
            />
          </Tooltip>
        ))}
      </nav>
      <div className={styles.railUtilities}>
        {(["settings", "about"] as const).map((p) => (
          <Tooltip
            key={p}
            position="right"
            label={
              shortcutHint(p, nativeOs())
                ? `${navigation[p]} (${shortcutHint(p, nativeOs())})`
                : navigation[p]
            }
          >
            <NavLink
              component="button"
              className={styles.railLink}
              color="accent"
              active={page === p}
              aria-current={page === p ? "page" : undefined}
              label={navigation[p]}
              leftSection={icons[p]}
              onClick={() => open(p)}
            />
          </Tooltip>
        ))}
        {children}
      </div>
    </aside>
  );
}
