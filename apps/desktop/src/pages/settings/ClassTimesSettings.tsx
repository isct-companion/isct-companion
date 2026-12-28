import { useState } from "react";
import { t } from "../../i18n";
import { Button, Fieldset, Group, Stack, Text, TextInput } from "@mantine/core";
import { SettingsHeader } from "./parts";
import {
  DEFAULT_TEACHING_PERIODS,
  type TeachingPeriod,
} from "../../generated/persistence";
import { errorText } from "../../lib/error-text";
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
   * started from. */
  const [editing, setEditing] = useState<{
    shown: AcademicProfile;
    times: TeachingPeriod[] | null;
  }>();
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const custom = editing ? editing.times : (profile.teachingPeriods ?? null);
  const times = custom ?? DEFAULT_TEACHING_PERIODS;
  const edit = (next: TeachingPeriod[] | null) =>
    setEditing({ shown: editing?.shown ?? profile, times: next });
  const stop = () => {
    setEditing(undefined);
    setError("");
  };
  const commit = async () => {
    if (!editing || saving) return;
    setSaving(true);
    try {
      await save(editing.shown, {
        ...editing.shown,
        teachingPeriods: editing.times,
      });
      stop();
      notify(t("settings.classTimes.saved"));
    } catch (reason) {
      setError(errorText(reason));
    } finally {
      setSaving(false);
    }
  };
  return (
    <>
      <SettingsHeader
        back={{ title: "settings.academicCalendar.study", open: back }}
        title="settings.classTimes.title"
        description="settings.classTimes.setsTheClockTimesFor"
      />
      <Fieldset
        variant="unstyled"
        data-setting="teaching-periods"
        disabled={saving}
      >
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
                    value={slot[field]}
                    aria-label={t(
                      field === "startTime"
                        ? "settings.classTimes.periodsStartTime"
                        : "settings.classTimes.periodsEndTime",
                      { periods },
                    )}
                    onChange={(event) =>
                      edit(
                        times.map((row, at) =>
                          at === index
                            ? { ...row, [field]: event.target.value }
                            : row,
                        ),
                      )
                    }
                  />
                ))}
              </Group>
            );
          })}
        </Stack>
      </Fieldset>
      {error && (
        <Text size="sm" c="danger" role="alert" mt="space4">
          {error}
        </Text>
      )}
      <Group justify="flex-end" gap="space4" mt="space6">
        {custom && (
          <Button
            variant="subtle"
            mr="auto"
            disabled={saving}
            onClick={() => edit(null)}
          >
            {t("settings.classTimes.useOfficialTimes")}
          </Button>
        )}
        {editing && (
          <Button
            variant="subtle"
            color="muted"
            disabled={saving}
            onClick={stop}
          >
            {t("common.cancel")}
          </Button>
        )}
        <Button disabled={saving || !editing} onClick={() => void commit()}>
          {t("common.save")}
        </Button>
      </Group>
    </>
  );
}
