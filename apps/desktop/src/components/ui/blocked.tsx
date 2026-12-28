import { Alert, Button, Group, Loader, Text } from "@mantine/core";
import { CircleAlert, type LucideIcon } from "lucide-react";
import type { ReactNode } from "react";
import { t } from "../../i18n";
import styles from "./blocked.module.scss";

/**
 * An error that makes a page or panel unusable (slotledger
 * approach/loading-skeleton): a banner at its top with one line and one
 * "Retry". Transient results go to the toast instead.
 */
export const ErrorBanner = ({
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
}) => (
  <Alert
    className={className}
    color="danger"
    icon={<CircleAlert size={16} strokeWidth={1.75} aria-hidden />}
  >
    <Group gap="space-4" wrap="nowrap">
      <Text flex={1} truncate title={title}>
        {children}
      </Text>
      {onRetry && (
        <Button
          size="compact-xs"
          variant="outline"
          color="danger"
          onClick={onRetry}
        >
          {t("common.retry")}
        </Button>
      )}
    </Group>
  </Alert>
);

/**
 * Takes a blocked view's place (slotledger hhdakh). The tone says who acts:
 * accent the app, warn nobody until `time`, danger the person.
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
      className={styles.cover}
      role={tone === "danger" ? "alert" : "status"}
      aria-busy={busy || undefined}
    >
      <div className={styles.coverCard} data-tone={tone}>
        <span className={styles.coverBadge}>
          {busy ? (
            <Loader size={20} color={tone} />
          ) : (
            <Icon aria-hidden size={22} strokeWidth={1.75} />
          )}
        </span>
        <p className={styles.coverTitle}>{title}</p>
        {time && <span className={styles.coverTime}>{time}</span>}
        {children && <div className={styles.coverActions}>{children}</div>}
      </div>
    </div>
  );
}
