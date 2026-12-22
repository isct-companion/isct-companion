import type { ReactNode, Ref, RefObject } from "react";
import { PanelLeft } from "lucide-react";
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
  firstCollapsible = false,
  secondCollapsible = false,
  firstPanelRef,
  onFirstCollapse,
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
  firstCollapsible?: boolean;
  /** Dragged down to its edge, the second panel folds; the separator stays
   * to pull it back. */
  secondCollapsible?: boolean;
  firstPanelRef?: Ref<PanelImperativeHandle | null>;
  onFirstCollapse?: (collapsed: boolean) => void;
}) {
  const { defaultLayout, onLayoutChanged } = useDefaultLayout({
    id: `workspace:${id}`,
    onlySaveAfterUserInteractions: !firstCollapsible,
  });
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
        firstCollapsible
          ? (layout) => onFirstCollapse?.(layout[`${id}-first`] === 0)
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
        collapsible={firstCollapsible}
        collapsedSize={0}
        collapsedThreshold={48}
        panelRef={firstPanelRef}
        minSize={firstMin}
        maxSize={firstMax ?? (secondCollapsible ? "100%" : "75%")}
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
        collapsible={secondCollapsible}
        collapsedSize={0}
        minSize={secondMin}
        maxSize={secondMax ?? (firstCollapsible ? "100%" : "80%")}
      >
        {children[1]}
      </Panel>
    </Group>
  );
}

/** The button that folds a collapsible first panel away and back, as a
 * Mac app's sidebar button does. */
export function WorkspaceSidebarToggle({
  panel,
  collapsed,
  controls,
  onToggle,
}: {
  panel: RefObject<PanelImperativeHandle | null>;
  collapsed: boolean;
  /** The id of the first panel's content. */
  controls: string;
  onToggle?: () => void;
}) {
  return (
    <Tooltip label={t("common.toggleSidebar")}>
      <button
        type="button"
        className="workspaceSidebarToggle"
        aria-label={t("common.toggleSidebar")}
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
        <PanelLeft size={18} strokeWidth={1.75} aria-hidden />
      </button>
    </Tooltip>
  );
}
