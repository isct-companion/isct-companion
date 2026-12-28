import {
  Alert,
  Button,
  Group,
  Loader,
  Text,
  type AlertProps,
} from "@mantine/core";
import {
  CircleAlert,
  CircleCheck,
  Info,
  TriangleAlert,
  type LucideIcon,
} from "lucide-react";
import type { ComponentProps, ReactNode } from "react";
import { t } from "../../i18n";
import styles from "./blocked.module.scss";

const noticeLooks = {
  neutral: { color: "muted", Icon: Info },
  ok: { color: "ok", Icon: CircleCheck },
  warn: { color: "warn", Icon: TriangleAlert },
  danger: { color: "danger", Icon: CircleAlert },
} as const;

/**
 * One line about the page or panel it stands in, with at most one action: the
 * state of something, a warning, an error. It stays while it holds;
 * the result of an action goes to the toast instead (slotledger
 * approach/loading-skeleton).
 */
export function Notice({
  tone,
  action,
  title,
  children,
  ...props
}: Omit<AlertProps, "title" | "color" | "icon"> &
  Omit<ComponentProps<"div">, "color" | "ref"> & {
    tone: keyof typeof noticeLooks;
    /** The underlying message, for hover; the line itself stays short. */
    title?: string;
    /** One small button, or nothing. */
    action?: ReactNode;
  }) {
  const { color, Icon } = noticeLooks[tone];
  return (
    <Alert
      role={tone === "neutral" || tone === "ok" ? "status" : "alert"}
      color={color}
      icon={<Icon size={16} aria-hidden />}
      {...props}
    >
      <Group gap="space4" wrap="nowrap">
        <Text
          size="sm"
          flex={1}
          miw={0}
          title={title}
          className={styles.noticeText}
        >
          {children}
        </Text>
        {action}
      </Group>
    </Alert>
  );
}

/** An error that makes a page or panel unusable: one line and one "Retry". */
export const ErrorBanner = ({
  onRetry,
  children,
  ...props
}: Omit<ComponentProps<typeof Notice>, "tone" | "action"> & {
  onRetry?: () => void;
}) => (
  <Notice
    {...props}
    tone="danger"
    action={
      onRetry && (
        <Button
          size="compact-xs"
          variant="outline"
          color="danger"
          onClick={onRetry}
        >
          {t("common.retry")}
        </Button>
      )
    }
  >
    {children}
  </Notice>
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
            <Icon aria-hidden size={22} />
          )}
        </span>
        <p className={styles.coverTitle}>{title}</p>
        {time && <span className={styles.coverTime}>{time}</span>}
        {children && <div className={styles.coverActions}>{children}</div>}
      </div>
    </div>
  );
}
