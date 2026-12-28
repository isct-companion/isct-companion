import { useRef, useState, type FormEvent } from "react";
import { t } from "../../i18n";
import { confirmAction } from "../../components/confirm";
import { SettingsGroup } from "../../components/forms";
import { Button, TextInput, UnstyledButton, Paper } from "@mantine/core";
import type { AcademicYearConfig } from "../../generated/persistence";
import { formatDay } from "../../lib/civil-date";
import { errorText } from "../../lib/error-text";
import type { AcademicProfile, Workspace } from "../../lib/model";
import type { AcademicYearCalendar } from "../../platform/core-query";
import clsx from "clsx";
import styles from "./settings.module.scss";
import forms from "../../components/forms.module.scss";

const QUARTERS = ["1Q", "2Q", "3Q", "4Q"] as const;
type Starts = AcademicYearConfig["quarterStarts"];

/** One academic year's quarters. A year has either the official dates or
 * four starts of the person's own, so they are edited together. */
export function QuarterSettings({
  view,
  profile,
  save,
  notify,
  readOnly,
  locale,
}: {
  view: AcademicYearCalendar;
  profile: AcademicProfile;
  /** Core stores only the fields changed from `shown`, and refuses one
   * changed elsewhere since. */
  save: (shown: AcademicProfile, edited: AcademicProfile) => Promise<unknown>;
  notify: (message: string) => void;
  readOnly: boolean;
  locale: Workspace["settings"]["locale"];
}) {
  const { year, quarters } = view;
  const own = profile.years.find((row) => row.academicYear === year);
  const [editing, setEditing] = useState<{
    shown: AcademicProfile;
    starts: Starts;
    first: keyof Starts;
  }>();
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const form = useRef<HTMLFormElement>(null);

  const edit = (quarter: keyof Starts) => {
    if (editing) {
      const field = form.current?.elements.namedItem(quarter);
      if (field instanceof HTMLElement) field.focus();
      return;
    }
    const official = (id: keyof Starts) =>
      quarters.find((row) => row.quarter === id)?.from ?? "";
    setEditing({
      shown: profile,
      first: quarter,
      starts: own?.quarterStarts ?? {
        "1Q": official("1Q"),
        "2Q": official("2Q"),
        "3Q": official("3Q"),
        "4Q": official("4Q"),
      },
    });
  };
  const stop = () => {
    setEditing(undefined);
    setError("");
  };
  /** Without `starts` the year follows the official calendar again. */
  const store = async (starts?: Starts) => {
    if (!editing || saving) return;
    setSaving(true);
    try {
      const { shown } = editing;
      const others = shown.years.filter((row) => row.academicYear !== year);
      await save(shown, {
        ...shown,
        years: starts
          ? [...others, { academicYear: year, quarterStarts: starts }]
          : others,
      });
      stop();
      notify(t("settings.academicCalendar.calendarSaved"));
    } catch (reason) {
      setError(errorText(reason));
    } finally {
      setSaving(false);
    }
  };
  const takeOfficial = async () => {
    const confirmed = await confirmAction(
      t("settings.academicCalendar.useOfficialConfirm", {
        date: t("timetable.academicYear", { year }),
      }),
      t("settings.academicCalendar.useOfficial"),
    );
    if (confirmed) await store();
  };

  return (
    <SettingsGroup title="settings.academicCalendar.quarters">
      <div className={styles.quarterGrid} data-setting="quarters">
        {quarters.map((quarter) => {
          const content = (
            <>
              <b>{quarter.quarter}</b>
              <span>
                {formatDay(quarter.from, locale)} –{" "}
                {formatDay(quarter.to, locale)}
              </span>
              {quarter.origin === "own" && (
                <small>{t("settings.academicCalendar.setByYou")}</small>
              )}
            </>
          );
          return readOnly ? (
            <div key={quarter.quarter}>{content}</div>
          ) : (
            <UnstyledButton
              key={quarter.quarter}
              aria-expanded={editing !== undefined}
              onClick={() => edit(quarter.quarter)}
            >
              {content}
            </UnstyledButton>
          );
        })}
      </div>
      {!readOnly && !editing && quarters.length === 0 && (
        <div className={forms.actions}>
          <Button variant="subtle" onClick={() => edit("1Q")}>
            ＋ {t("settings.academicCalendar.setQuarterStarts")}
          </Button>
        </div>
      )}
      {editing && (
        <Paper
          component="form"
          withBorder
          ref={form}
          className={styles.calendarEditor}
          onSubmit={(event: FormEvent) => {
            event.preventDefault();
            void store(editing.starts);
          }}
        >
          <p className={clsx(styles.settingsNote, forms.wide)}>
            {t("settings.academicCalendar.quarterStartsReplaceOfficial")}
          </p>
          {QUARTERS.map((quarter) => (
            <label key={quarter}>
              {quarter}
              <TextInput
                required
                type="date"
                name={quarter}
                autoFocus={quarter === editing.first}
                disabled={saving}
                value={editing.starts[quarter]}
                onChange={(event) =>
                  setEditing({
                    ...editing,
                    starts: {
                      ...editing.starts,
                      [quarter]: event.target.value,
                    },
                  })
                }
              />
            </label>
          ))}
          {error && (
            <p className={clsx(forms.formError, forms.wide)} role="alert">
              {error}
            </p>
          )}
          <div className={clsx(forms.actions, forms.end, forms.wide)}>
            {own && (
              <Button
                variant="subtle"
                disabled={saving}
                onClick={() => void takeOfficial()}
              >
                {t("settings.academicCalendar.useOfficial")}
              </Button>
            )}
            <Button variant="light" disabled={saving} onClick={stop}>
              {t("common.cancel")}
            </Button>
            <Button type="submit" disabled={saving}>
              {t("common.save")}
            </Button>
          </div>
        </Paper>
      )}
    </SettingsGroup>
  );
}
