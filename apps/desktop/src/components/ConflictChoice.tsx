import { t } from "../i18n";
import { Button, Group, Stack, Text } from "./ui";

/** The person's value beside the published one, and the two ways to settle
 * it. What holds this saves the choice, and is `busy` as a whole meanwhile. */
export function ConflictChoice({
  label,
  mine,
  published,
  busy,
  onKeep,
  onFollow,
}: {
  label: string;
  mine: string;
  published: string;
  busy: boolean;
  onKeep: () => void;
  onFollow: () => void;
}) {
  return (
    <Stack gap="space-3">
      <Text fw={600}>{label}</Text>
      <Text size="sm">{t("exam.yourEditValue", { value: mine })}</Text>
      <Text size="sm">{t("sessionReview.now", { value: published })}</Text>
      <Group justify="flex-end">
        <Button variant="default" disabled={busy} onClick={onKeep}>
          {t("exam.keepMine")}
        </Button>
        <Button variant="default" disabled={busy} onClick={onFollow}>
          {t("exam.usePublished")}
        </Button>
      </Group>
    </Stack>
  );
}
