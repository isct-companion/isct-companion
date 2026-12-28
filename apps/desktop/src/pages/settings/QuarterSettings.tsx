import { useRef, useState } from "react";
import { t } from "../../i18n";
import { confirmAction } from "../../components/confirm";
import { InlineEditor, SettingsGroup } from "./parts";
import { Button, Paper, SimpleGrid, Text, TextInput } from "@mantine/core";
import type { AcademicYearConfig } from "../../generated/persistence";
import { formatDay } from "../../lib/civil-date";
import { errorText } from "../../lib/error-text";
import type { AcademicProfile, Workspace } from "../../lib/model";
import type { AcademicYearCalendar } from "../../api/core-query";
import styles from "./settings.module.scss";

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
      {/* By the pane's width: two rows of two in a narrow one. */}
      <SimpleGrid
        type="container"
        cols={{ base: 2, "560px": 4 }}
        spacing="space4"
        pt="space3"
        data-setting="quarters"
      >
        {quarters.map((quarter) => {
          const content = (
            <>
              <Text size="sm" fw={600}>
                {quarter.quarter}
              </Text>
              <Text size="sm">
                {formatDay(quarter.from, locale)} –{" "}
                {formatDay(quarter.to, locale)}
              </Text>
              {quarter.origin === "own" && (
                <Text size="xs" c="muted">
                  {t("settings.academicCalendar.setByYou")}
                </Text>
              )}
            </>
          );
          return readOnly ? (
            <Paper key={quarter.quarter} withBorder radius="sm" p="space5">
              {content}
            </Paper>
          ) : (
            <Paper
              key={quarter.quarter}
              component="button"
              type="button"
              withBorder
              radius="sm"
              p="space5"
              ta="start"
              className={styles.quarter}
              aria-expanded={editing !== undefined}
              onClick={() => edit(quarter.quarter)}
            >
              {content}
            </Paper>
          );
        })}
      </SimpleGrid>
      {!readOnly && !editing && quarters.length === 0 && (
        <Button variant="subtle" onClick={() => edit("1Q")}>
          ＋ {t("settings.academicCalendar.setQuarterStarts")}
        </Button>
      )}
      {editing && (
        <InlineEditor
          ref={form}
          saving={saving}
          error={error}
          onSubmit={() => void store(editing.starts)}
          onCancel={stop}
          secondary={
            own && (
              <Button
                variant="subtle"
                mr="auto"
                disabled={saving}
                onClick={() => void takeOfficial()}
              >
                {t("settings.academicCalendar.useOfficial")}
              </Button>
            )
          }
        >
          <Text size="sm" c="muted">
            {t("settings.academicCalendar.quarterStartsReplaceOfficial")}
          </Text>
          <SimpleGrid cols={2} spacing="space6" verticalSpacing="space5">
            {QUARTERS.map((quarter) => (
              <TextInput
                key={quarter}
                label={quarter}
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
            ))}
          </SimpleGrid>
        </InlineEditor>
      )}
    </SettingsGroup>
  );
}
