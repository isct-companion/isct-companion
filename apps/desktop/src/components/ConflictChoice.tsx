import { t } from "../i18n";
import { Button, Group, Stack, Text } from "./ui";
import { useSubmissionGuard } from "./use-submission-guard";

/** The person's value beside the published one, and the two ways to settle
 * it. The caller saves the choice and closes what holds this once it is
 * stored; a choice that fails says why here. */
export function ConflictChoice({
  label,
  mine,
  published,
  onKeep,
  onFollow,
}: {
  label: string;
  mine: string;
  published: string;
  onKeep: () => Promise<void>;
  onFollow: () => Promise<void>;
}) {
  const { busy, error, run } = useSubmissionGuard();
  return (
    <Stack gap="space-3" aria-busy={busy}>
      <Text fw={600}>{label}</Text>
      <Text size="sm">{t("exam.yourEditValue", { value: mine })}</Text>
      <Text size="sm">{t("sessionReview.now", { value: published })}</Text>
      {error && (
        <p className="formError" role="alert">
          {error}
        </p>
      )}
      <Group justify="flex-end">
        <Button
          variant="default"
          disabled={busy}
          onClick={() => void run(onKeep)}
        >
          {t("exam.keepMine")}
        </Button>
        <Button
          variant="default"
          disabled={busy}
          onClick={() => void run(onFollow)}
        >
          {t("exam.usePublished")}
        </Button>
      </Group>
    </Stack>
  );
}
