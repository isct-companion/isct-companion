import {
  Button,
  Group,
  NumberInput,
  SimpleGrid,
  Stack,
  Text,
  TextInput,
} from "@mantine/core";
import { Modal } from "../../components/ui";
import { useState } from "react";
import type { IntensiveSchedule } from "../../lib/model";
import { editedRow } from "../../lib/workspace-intents";
import type { EditedRow } from "../../generated/persistence";
import { scheduleQuery } from "../../api/core-query";
import { useSubmissionGuard } from "../../hooks/use-submission-guard";
import { t } from "../../i18n";
import { periodsLabel } from "../../lib/periods";

export function IntensiveEditor({
  value,
  opened,
  close,
  save,
}: {
  value?: IntensiveSchedule;
  opened: boolean;
  close: () => void;
  /** `editing` is the schedule as the editor opened on it, if any. */
  save: (
    value: Pick<IntensiveSchedule, "from" | "to" | "periods" | "days" | "room">,
    editing: EditedRow | undefined,
  ) => Promise<unknown> | void;
}) {
  const submission = useSubmissionGuard();
  const [editing] = useState(() => value && editedRow(value));
  const [from, setFrom] = useState(value?.from ?? "");
  const [to, setTo] = useState(value?.to ?? "");
  const [first, setFirst] = useState(value?.periods[0] ?? 1);
  const [last, setLast] = useState(value?.periods[1] ?? 6);
  const [days, setDays] = useState(value?.days ?? []);
  const [error, setError] = useState("");
  const quickSet = async () => {
    try {
      const value = await scheduleQuery({
        kind: "intensiveDays",
        from,
        to,
        periods: [first, last],
      });
      setDays(value);
      setError("");
    } catch (cause) {
      setError(
        cause instanceof Error ? cause.message : t("courses.invalidRange"),
      );
    }
  };
  return (
    <Modal
      opened={opened}
      onClose={() => !submission.busy && close()}
      closeOnClickOutside={!submission.busy}
      closeOnEscape={!submission.busy}
      title={t("courses.intensiveDates")}
      size="lg"
    >
      <Stack aria-busy={submission.busy}>
        <SimpleGrid cols={2} spacing="space6">
          <TextInput
            type="date"
            label={t("courses.from")}
            value={from}
            onChange={(e) => setFrom(e.currentTarget.value)}
          />
          <TextInput
            type="date"
            label={t("courses.to")}
            value={to}
            onChange={(e) => setTo(e.currentTarget.value)}
          />
        </SimpleGrid>
        <SimpleGrid cols={2} spacing="space6">
          <NumberInput
            label={t("courses.firstPeriod")}
            min={1}
            max={10}
            value={first}
            onChange={(v) => setFirst(Number(v))}
          />
          <NumberInput
            label={t("courses.lastPeriod")}
            min={1}
            max={10}
            value={last}
            onChange={(v) => setLast(Number(v))}
          />
        </SimpleGrid>
        <Button variant="light" onClick={() => void quickSet()}>
          {t("courses.setEveryDayInRange")}
        </Button>
        {(error || submission.error) && (
          <Text size="sm" c="danger" role="alert">
            {error || submission.error}
          </Text>
        )}
        {days.map((day) => (
          <Group key={day.date} justify="space-between">
            <Text>
              {[day.date, periodsLabel(day.periods)]
                .filter(Boolean)
                .join(" · ")}
            </Text>
            <Button
              variant="subtle"
              color="danger"
              onClick={() =>
                setDays((current) =>
                  current.filter((item) => item.date !== day.date),
                )
              }
            >
              {t("common.remove")}
            </Button>
          </Group>
        ))}
        <Group justify="flex-end" gap="space4">
          <Button
            variant="subtle"
            color="muted"
            disabled={submission.busy}
            onClick={close}
          >
            {t("common.cancel")}
          </Button>
          <Button
            disabled={submission.busy || !days.length}
            onClick={() => {
              setError("");
              void submission.run(() =>
                save({ from, to, periods: [first, last], days }, editing),
              );
            }}
          >
            {t("common.save")}
          </Button>
        </Group>
      </Stack>
    </Modal>
  );
}
