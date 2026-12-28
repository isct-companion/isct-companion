import { useState } from "react";
import { t } from "../../i18n";
import { Button, TextInput } from "@mantine/core";
import { SettingsHeader } from "../../components/forms";
import {
  DEFAULT_TEACHING_PERIODS,
  type TeachingPeriod,
} from "../../generated/persistence";
import { errorText } from "../../lib/error-text";
import type { AcademicProfile } from "../../lib/model";
import clsx from "clsx";
import styles from "./settings.module.scss";
import forms from "../../components/forms.module.scss";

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
      <fieldset
        className={styles.classTimes}
        data-setting="teaching-periods"
        disabled={saving}
      >
        <div className={styles.classTimesHeads} aria-hidden>
          <span>{t("settings.classTimes.periods")}</span>
          <span>{t("common.startTime")}</span>
          <span>{t("common.endTime")}</span>
        </div>
        {times.map((slot, index) => {
          const periods = slot.periods.join("–");
          return (
            <div key={periods}>
              <b>{periods}</b>
              {(["startTime", "endTime"] as const).map((field) => (
                <TextInput
                  key={field}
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
            </div>
          );
        })}
      </fieldset>
      {error && (
        <p className={forms.formError} role="alert">
          {error}
        </p>
      )}
      <div className={clsx(forms.actions, forms.end, styles.classTimesActions)}>
        {custom && (
          <Button variant="subtle" disabled={saving} onClick={() => edit(null)}>
            {t("settings.classTimes.useOfficialTimes")}
          </Button>
        )}
        {editing && (
          <Button variant="light" disabled={saving} onClick={stop}>
            {t("common.cancel")}
          </Button>
        )}
        <Button disabled={saving || !editing} onClick={() => void commit()}>
          {t("common.save")}
        </Button>
      </div>
    </>
  );
}
