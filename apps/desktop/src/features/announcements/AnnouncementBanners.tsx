import { CircleAlert, Info, TriangleAlert } from "lucide-react";
import type {
  AnnouncementSeverity,
  AnnouncementView,
} from "../../generated/persistence";
import { t } from "../../i18n";
import { workspaceActions } from "../../stores/workspace";
import { ExternalLink } from "../../components/ExternalLink";
import { Alert, CloseButton, Stack, Text } from "@mantine/core";
import { Disclosure } from "../../components/ui";
import { notify } from "../../stores/notifications";

/** Each severity's tint and leading icon. */
const severities = {
  info: { color: "accent", Icon: Info },
  warning: { color: "warn", Icon: TriangleAlert },
  critical: { color: "danger", Icon: CircleAlert },
} as const satisfies Record<AnnouncementSeverity, object>;

export function AnnouncementIcon({
  severity,
}: {
  severity: AnnouncementSeverity;
}) {
  const { Icon } = severities[severity];
  return <Icon size={18} strokeWidth={1.75} aria-hidden />;
}

/** The whole text and, below it, where to go. */
export function AnnouncementBody({ item }: { item: AnnouncementView }) {
  return (
    <>
      <Text size="sm" style={{ whiteSpace: "pre-wrap" }}>
        {item.body}
      </Text>
      {item.action && (
        <ExternalLink href={item.action.url}>{item.action.label}</ExternalLink>
      )}
    </>
  );
}

const dismiss = (item: AnnouncementView) =>
  void workspaceActions
    .mutate({ kind: "dismissAnnouncement", id: item.id })
    .catch(notify.error);

/** Closes an announcement for good on this device; nothing for one that
 * may not be closed, which stays until it ends. */
export function AnnouncementClose({
  item,
  className,
}: {
  item: AnnouncementView;
  className?: string;
}) {
  if (!item.closable) return null;
  return (
    <CloseButton
      className={className}
      aria-label={t("common.close")}
      onClick={() => dismiss(item)}
    />
  );
}

function AnnouncementBanner({ item }: { item: AnnouncementView }) {
  return (
    <Alert
      role={item.severity === "critical" ? "alert" : "status"}
      color={severities[item.severity].color}
      icon={<AnnouncementIcon severity={item.severity} />}
      title={item.title}
      withCloseButton={item.closable}
      closeButtonLabel={t("common.close")}
      onClose={() => dismiss(item)}
    >
      <AnnouncementBody item={item} />
    </Alert>
  );
}

export function AnnouncementBanners({
  items,
}: {
  items?: readonly AnnouncementView[];
}) {
  const [first, ...others] = items ?? [];
  if (!first) return null;
  return (
    <Stack gap="space-3">
      <AnnouncementBanner item={first} />
      {others.length > 0 && (
        <Disclosure label={t("announcements.more", { count: others.length })}>
          <Stack gap="space-3" mt="space-3">
            {others.map((item) => (
              <AnnouncementBanner key={item.id} item={item} />
            ))}
          </Stack>
        </Disclosure>
      )}
    </Stack>
  );
}
