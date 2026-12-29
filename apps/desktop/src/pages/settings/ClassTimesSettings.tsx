import { isNotEmpty, useForm } from "@mantine/form";
import { t } from "../../i18n";
import { Button, Fieldset, Group, Stack, Text, TextInput } from "@mantine/core";
import { FormActions } from "../../components/ui";
import { SettingsHeader } from "./parts";
import {
  DEFAULT_TEACHING_PERIODS,
  type TeachingPeriod,
} from "../../generated/persistence";
import {
  focusFirstError,
  useFormGuard,
} from "../../hooks/use-submission-guard";
import type { AcademicProfile } from "../../lib/model";

/** The first column, under its heading. */
const PERIODS_WIDTH = 60;

/** The clock times of periods 1–12, for a program that keeps its own. */
export function ClassTimesSettings({
  profile,
  save,
  notify,
  back,
}: {
  profile: AcademicProfile;
  /** Core stores only the fields changed from `shown`, and refuses one
   * changed elsewhere since. */
  save: (shown: AcademicProfile, edited: AcademicProfile) => Promise<unknown>;
  notify: (message: string) => void;
  back: () => void;
}) {
  /** `times` is null for the official times; `shown` is the profile the edit
   * started from, absent until something is edited. */
  const form = useForm<{
    shown?: AcademicProfile;
    times: TeachingPeriod[] | null;
  }>({
    initialValues: { shown: undefined, times: null },
    // Why a save failed stays on screen while the times are corrected.
    clearInputErrorOnChange: false,
    validate: {
      times: {
        startTime: isNotEmpty(t("forms.required")),
        endTime: isNotEmpty(t("forms.required")),
      },
    },
  });
  const run = useFormGuard(form);
  const { submitting: saving } = form;
  const { shown } = form.values;
  const custom = shown ? form.values.times : (profile.teachingPeriods ?? null);
  const times = custom ?? DEFAULT_TEACHING_PERIODS;
  const edit = (next: TeachingPeriod[] | null) =>
    form.setValues({ shown: shown ?? profile, times: next });
  return (
    <>
      <SettingsHeader
        back={{ title: "settings.academicCalendar.study", open: back }}
        title="settings.classTimes.title"
        description="settings.classTimes.setsTheClockTimesFor"
      />
      <form
        noValidate
        onSubmit={form.onSubmit(
          ({ shown, times }) =>
            run(async () => {
              if (!shown) return;
              await save(shown, { ...shown, teachingPeriods: times });
              form.reset();
              notify(t("settings.classTimes.saved"));
            }),
          focusFirstError,
        )}
      >
        <Fieldset data-setting="teaching-periods" disabled={saving}>
          <Stack gap="space3">
            <Group gap="space4" wrap="nowrap" aria-hidden>
              <Text size="sm" c="muted" w={PERIODS_WIDTH}>
                {t("settings.classTimes.periods")}
              </Text>
              <Text size="sm" c="muted" flex={1}>
                {t("common.startTime")}
              </Text>
              <Text size="sm" c="muted" flex={1}>
                {t("common.endTime")}
              </Text>
            </Group>
            {times.map((slot, index) => {
              const periods = slot.periods.join("–");
              return (
                <Group key={periods} gap="space4" wrap="nowrap">
                  <Text fw={500} w={PERIODS_WIDTH}>
                    {periods}
                  </Text>
                  {(["startTime", "endTime"] as const).map((field) => (
                    <TextInput
                      key={field}
                      flex={1}
                      type="time"
                      required
                      {...form.getInputProps(`times.${index}.${field}`)}
                      value={slot[field]}
                      aria-label={t(
                        field === "startTime"
                          ? "settings.classTimes.periodsStartTime"
                          : "settings.classTimes.periodsEndTime",
                        { periods },
                      )}
                      onChange={(event) => {
                        form.clearFieldError(`times.${index}.${field}`);
                        edit(
                          times.map((row, at) =>
                            at === index
                              ? { ...row, [field]: event.target.value }
                              : row,
                          ),
                        );
                      }}
                    />
                  ))}
                </Group>
              );
            })}
          </Stack>
        </Fieldset>
        <FormActions
          error={form.errors.root}
          mt="space6"
          busy={saving}
          start={
            custom && (
              <Button
                variant="subtle"
                disabled={saving}
                onClick={() => {
                  form.clearErrors();
                  edit(null);
                }}
              >
                {t("settings.classTimes.useOfficialTimes")}
              </Button>
            )
          }
          onCancel={shown && form.reset}
          submitProps={{ disabled: !shown }}
        />
      </form>
    </>
  );
}
