import {
  Button,
  Group,
  NumberInput,
  SimpleGrid,
  Stack,
  Text,
  TextInput,
} from "@mantine/core";
import { isNotEmpty, useForm } from "@mantine/form";
import { FormActions, Modal } from "../../components/ui";
import { useState } from "react";
import type { IntensiveSchedule } from "../../lib/model";
import { editedRow } from "../../lib/workspace-intents";
import type { EditedRow } from "../../generated/persistence";
import { scheduleQuery } from "../../api/core-query";
import {
  focusField,
  focusFirstError,
  useFormGuard,
} from "../../hooks/use-submission-guard";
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
  const [editing] = useState(() => value && editedRow(value));
  const form = useForm({
    initialValues: {
      from: value?.from ?? "",
      to: value?.to ?? "",
      first: value?.periods[0] ?? 1,
      last: value?.periods[1] ?? 6,
      days: value?.days ?? [],
    },
    // Core reads no date from an empty field.
    validate: {
      from: isNotEmpty(t("forms.required")),
      to: isNotEmpty(t("forms.required")),
    },
  });
  const run = useFormGuard(form);
  const { from, to, first, last, days } = form.values;
  const quickSet = async (button: HTMLButtonElement) => {
    const missing = (["from", "to"] as const).filter(
      (field) => form.validateField(field).hasError,
    );
    if (missing.length) {
      focusField(button.form ?? undefined, missing[0]);
      return;
    }
    try {
      const value = await scheduleQuery({
        kind: "intensiveDays",
        from,
        to,
        periods: [first, last],
      });
      form.setFieldValue("days", value);
      form.clearErrors();
    } catch (cause) {
      form.setFieldError(
        "root",
        cause instanceof Error ? cause.message : t("courses.invalidRange"),
      );
    }
  };
  return (
    <Modal
      opened={opened}
      busy={form.submitting}
      onClose={close}
      title={t("courses.intensiveDates")}
      size="lg"
    >
      <form
        noValidate
        aria-busy={form.submitting}
        onSubmit={form.onSubmit(
          ({ from, to, first, last, days }) =>
            run(() =>
              save({ from, to, periods: [first, last], days }, editing),
            ),
          focusFirstError,
        )}
      >
        <Stack>
          <SimpleGrid cols={2} spacing="space6">
            <TextInput
              type="date"
              required
              label={t("courses.from")}
              {...form.getInputProps("from")}
            />
            <TextInput
              type="date"
              required
              label={t("courses.to")}
              {...form.getInputProps("to")}
            />
          </SimpleGrid>
          <SimpleGrid cols={2} spacing="space6">
            <NumberInput
              label={t("courses.firstPeriod")}
              min={1}
              max={10}
              {...form.getInputProps("first")}
              onChange={(v) => form.setFieldValue("first", Number(v))}
            />
            <NumberInput
              label={t("courses.lastPeriod")}
              min={1}
              max={10}
              {...form.getInputProps("last")}
              onChange={(v) => form.setFieldValue("last", Number(v))}
            />
          </SimpleGrid>
          <Button
            variant="light"
            onClick={(event) => void quickSet(event.currentTarget)}
          >
            {t("courses.setEveryDayInRange")}
          </Button>
          {days.map((day, index) => (
            <Group key={day.date} justify="space-between">
              <Text>
                {[day.date, periodsLabel(day.periods)]
                  .filter(Boolean)
                  .join(" · ")}
              </Text>
              <Button
                variant="subtle"
                color="danger"
                onClick={() => form.removeListItem("days", index)}
              >
                {t("common.remove")}
              </Button>
            </Group>
          ))}
          <FormActions
            error={form.errors.root}
            busy={form.submitting}
            onCancel={close}
            submitProps={{ disabled: !days.length }}
          />
        </Stack>
      </form>
    </Modal>
  );
}
