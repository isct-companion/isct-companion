import type { LucideIcon } from "lucide-react";
import { CircleAlert, Inbox } from "lucide-react";
import type { ReactNode } from "react";
import { cx } from "./layout";
import { t } from "../../i18n";

/**
 * The one empty state (slotledger approach/empty-state): a muted icon, one
 * short line and at most one action, centred. `compact` sits inside a list
 * or a narrow pane and keeps the icon small.
 */
export function EmptyState({
  icon: Icon = Inbox,
  action,
  compact,
  className,
  role,
  children,
}: {
  icon?: LucideIcon;
  action?: ReactNode;
  compact?: boolean;
  className?: string;
  role?: "status" | "alert";
  children: ReactNode;
}) {
  return (
    <div
      className={cx("uiEmpty", className)}
      data-compact={compact || undefined}
      role={role}
    >
      <Icon aria-hidden size={compact ? 18 : 28} strokeWidth={1.75} />
      <p>{children}</p>
      {action}
    </div>
  );
}

/**
 * An error that makes a page or panel unusable (slotledger
 * approach/feedback-banner-toast): a danger-soft banner at its top with one
 * line and one "Retry". Transient results go to the toast instead.
 */
export function ErrorBanner({
  onRetry,
  className,
  title,
  children,
}: {
  onRetry?: () => void;
  className?: string;
  /** The underlying message, for hover; the line itself stays short. */
  title?: string;
  children: ReactNode;
}) {
  return (
    <div className={cx("uiBanner", className)} role="alert" title={title}>
      <CircleAlert aria-hidden size={16} strokeWidth={1.75} />
      <p>{children}</p>
      {onRetry && (
        <button type="button" className="uiBannerAction" onClick={onRetry}>
          {t("common.retry")}
        </button>
      )}
    </div>
  );
}

/**
 * What takes a blocked view's place (slotledger hhdakh): a tinted badge (a
 * spinner while `busy`), one title, the time it carries on by itself, and at
 * most a primary and a secondary action, centred over where the view was.
 * The tone says who acts: accent the app, warn nobody until `time`, danger
 * the person.
 */
export function CoverPanel({
  tone,
  icon: Icon,
  busy,
  title,
  time,
  children,
}: {
  tone: "accent" | "warn" | "danger";
  icon: LucideIcon;
  busy?: boolean;
  title: string;
  time?: string;
  /** The panel's buttons, primary first. */
  children?: ReactNode;
}) {
  return (
    <div
      className="uiCover"
      role={tone === "danger" ? "alert" : "status"}
      aria-busy={busy || undefined}
    >
      <div className="uiCoverCard" data-tone={tone}>
        <span className="uiCoverBadge">
          {busy ? (
            <i className="schoolStatusSpinner uiCoverSpinner" aria-hidden />
          ) : (
            <Icon aria-hidden size={22} strokeWidth={1.75} />
          )}
        </span>
        <p className="uiCoverTitle">{title}</p>
        {time && <span className="uiCoverTime">{time}</span>}
        {children && <div className="uiCoverActions">{children}</div>}
      </div>
    </div>
  );
}
