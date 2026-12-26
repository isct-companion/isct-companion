import type { ReactNode, Ref, RefObject } from "react";
import { PanelLeft, PanelRight } from "lucide-react";
import {
  Group,
  Panel,
  Separator,
  useDefaultLayout,
  type PanelImperativeHandle,
} from "react-resizable-panels";
import { t } from "../i18n";
import "./resizable-workspace.css";
import { Tooltip } from "./ui";

/** Layout stays mounted while resizing is off, preserving readers and editors. */
export function ResizableWorkspace({
  id,
  enabled,
  children,
  firstSize,
  secondSize,
  firstMin = "20%",
  secondMin = "30%",
  firstMax,
  secondMax,
  collapsible,
  panelRef,
  onCollapse,
}: {
  id: string;
  enabled: boolean;
  children: [ReactNode, ReactNode];
  firstSize?: number | string;
  secondSize?: number | string;
  firstMin?: number | string;
  secondMin?: number | string;
  firstMax?: number | string;
  secondMax?: number | string;
  /** The panel that folds away to nothing, as a sidebar does. */
  collapsible?: "first" | "second";
  /** The collapsible panel's handle, for its toggle. */
  panelRef?: Ref<PanelImperativeHandle | null>;
  onCollapse?: (collapsed: boolean) => void;
}) {
  const { defaultLayout, onLayoutChanged } = useDefaultLayout({
    id: `workspace:${id}`,
    // A fold from the toggle is no pointer interaction, yet it is kept.
    onlySaveAfterUserInteractions: !collapsible,
  });
  const folds = (panel: "first" | "second") =>
    collapsible === panel
      ? {
          collapsible: true,
          collapsedSize: 0,
          collapsedThreshold: 48,
          panelRef,
        }
      : {};
  return (
    <Group
      id={`workspace-${id}`}
      className="splitWorkspace"
      data-resizable={enabled}
      disabled={!enabled}
      // Document-wide cursor overrides compete with native WKWebView cursors.
      disableCursor
      defaultLayout={defaultLayout}
      onLayoutChange={
        collapsible
          ? (layout) => onCollapse?.(layout[`${id}-${collapsible}`] === 0)
          : undefined
      }
      onLayoutChanged={(layout, meta) => {
        if (enabled) onLayoutChanged(layout, meta);
      }}
    >
      <Panel
        id={`${id}-first`}
        className="splitPane"
        defaultSize={firstSize}
        groupResizeBehavior={
          typeof firstSize === "number"
            ? "preserve-pixel-size"
            : "preserve-relative-size"
        }
        {...folds("first")}
        minSize={firstMin}
        // Either panel takes all the room when the other folds away.
        maxSize={firstMax ?? (collapsible === "second" ? "100%" : "75%")}
      >
        {children[0]}
      </Panel>
      <Separator
        className="workspaceSeparator"
        aria-label={t("resizableWorkspace.resizeWorkspace")}
        title={t("resizableWorkspace.dragToResizeDoubleClick")}
      />
      <Panel
        id={`${id}-second`}
        className="splitPane"
        defaultSize={secondSize}
        groupResizeBehavior={
          typeof secondSize === "number"
            ? "preserve-pixel-size"
            : "preserve-relative-size"
        }
        {...folds("second")}
        minSize={secondMin}
        maxSize={secondMax ?? (collapsible === "first" ? "100%" : "80%")}
      >
        {children[1]}
      </Panel>
    </Group>
  );
}

/** The button that folds a collapsible panel away and back, as a Mac app's
 * sidebar button does. */
export function WorkspaceSidebarToggle({
  panel,
  collapsed,
  controls,
  side = "first",
  label = t("common.toggleSidebar"),
  onToggle,
}: {
  panel: RefObject<PanelImperativeHandle | null>;
  collapsed: boolean;
  /** The id of the collapsible panel's content. */
  controls: string;
  /** Which panel it folds: the first sits on the left. */
  side?: "first" | "second";
  label?: string;
  onToggle?: () => void;
}) {
  const Icon = side === "first" ? PanelLeft : PanelRight;
  return (
    <Tooltip label={label}>
      <button
        type="button"
        className="workspaceSidebarToggle"
        aria-label={label}
        aria-expanded={!collapsed}
        aria-controls={controls}
        onClick={(event) => {
          const current = panel.current;
          if (!current) return;
          const wasCollapsed = current.isCollapsed();
          onToggle?.();
          if (wasCollapsed) current.expand();
          else current.collapse();

          const isCollapsed = current.isCollapsed();
          if (event.detail !== 0 || isCollapsed === wasCollapsed) return;
          const focusVisibleToggle = () => {
            if (document.activeElement !== document.body) return;
            const sidebar = document.getElementById(controls);
            if (!sidebar) return;
            const toggles = document.querySelectorAll<HTMLButtonElement>(
              `.workspaceSidebarToggle[aria-controls="${CSS.escape(controls)}"]`,
            );
            for (const toggle of toggles) {
              if (sidebar.contains(toggle) === isCollapsed) continue;
              toggle.focus({ preventScroll: true });
              if (document.activeElement === toggle) break;
            }
          };
          requestAnimationFrame(() => {
            focusVisibleToggle();
            // Resizing a narrow reader can move the control again after paint.
            requestAnimationFrame(focusVisibleToggle);
          });
        }}
      >
        <Icon size={18} strokeWidth={1.75} aria-hidden />
      </button>
    </Tooltip>
  );
}
