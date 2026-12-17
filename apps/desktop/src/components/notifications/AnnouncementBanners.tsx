import { CircleAlert, Info, TriangleAlert } from "lucide-react";
import type {
  AnnouncementSeverity,
  AnnouncementView,
} from "../../generated/persistence";
import { t } from "../../i18n";
import { workspaceActions } from "../../store/workspace";
import { ExternalLink } from "../ExternalLink";
import { Alert, CloseButton, Stack, Text } from "../ui";
import { notify } from "./notify";

/** Each severity's tint and leading icon. */
const severities = {
  info: { tone: "accent", Icon: Info },
  warning: { tone: "warn", Icon: TriangleAlert },
  critical: { tone: "danger", Icon: CircleAlert },
} as const satisfies Record<AnnouncementSeverity, object>;

function AnnouncementBanner({ item }: { item: AnnouncementView }) {
  const { tone, Icon } = severities[item.severity];
  return (
    <Alert
      role={item.severity === "critical" ? "alert" : "status"}
      tone={tone}
      icon={<Icon size={18} strokeWidth={1.75} />}
      title={item.title}
      end={
        item.closable && (
          <CloseButton
            onClick={() =>
              void workspaceActions
                .mutate({ kind: "dismissAnnouncement", id: item.id })
                .catch(notify.error)
            }
          />
        )
      }
    >
      <Text size="sm" style={{ whiteSpace: "pre-wrap" }}>
        {item.body}
      </Text>
      {item.action && (
        <ExternalLink href={item.action.url}>{item.action.label}</ExternalLink>
      )}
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
        <details>
          <summary>{t("announcements.more", { count: others.length })}</summary>
          <Stack gap="space-3" mt="space-3">
            {others.map((item) => (
              <AnnouncementBanner key={item.id} item={item} />
            ))}
          </Stack>
        </details>
      )}
    </Stack>
  );
}
