import { CalendarDays } from "lucide-react";
import {
  formatDay,
  formatJst,
  isCivilDate,
  tokyoDate,
} from "../../lib/civil-date";
import { useClock } from "../../hooks/use-clock";
import { refresh } from "../../api/sync-intents";
import { useSync } from "../../stores/sync";
import { labelText } from "../../features/sync/sync-text";
import { notify as appNotify } from "../../stores/notifications";
import { confirmAction } from "../../components/confirm";
import { Fragment, useEffect, useRef, useState } from "react";
import { t, type MessageKey } from "../../i18n";
import type {
  AcademicProfile,
  CalendarException,
  Workspace,
} from "../../lib/model";
import { editedRow } from "../../lib/workspace-intents";
import type { EditedRow } from "../../generated/persistence";
import {
  useScheduleQuery,
  type CalendarDayView,
  type CalendarOrigin,
} from "../../api/core-query";
import type { WorkspaceIntent } from "../../lib/workspace-intents";
import {
  Button,
  DataList,
  EmptyState,
  NavLink,
  Select,
  SimpleGrid,
  Stack,
  Text,
  TextInput,
} from "@mantine/core";
import { isNotEmpty, useForm } from "@mantine/form";
import { focusFirstError } from "../../hooks/use-submission-guard";
import { Notice } from "../../components/ui";
import { InlineEditor, SettingsGroup, SettingsHeader } from "./parts";
import { QuarterSettings } from "./QuarterSettings";
import { useSubscriptionViews } from "./subscription-status";

type Draft = Pick<
  CalendarException,
  "date" | "type" | "replacementDay" | "label"
>;
/** What the form edits: `row` is the exception as the editor opened on it,
 * absent for a new one. */
type Editing = { row?: EditedRow; fixedDate?: boolean };
const blank: Draft = {
  date: "",
  type: "no-class",
  replacementDay: undefined,
  label: "",
};

function weekdayName(day: number, locale: Workspace["settings"]["locale"]) {
  // 2024-01-01 was a Monday; day 1 = Monday … 7 = Sunday.
  return formatJst(new Date(Date.UTC(2024, 0, day)), locale, {
    weekday: "long",
  });
}

function describe(
  day: { type: string; replacementDay?: number },
  locale: Workspace["settings"]["locale"],
) {
  if (day.type === "replacement")
    return t("settings.academicCalendar.weekdayTimetable", {
      weekday: weekdayName(day.replacementDay || 1, locale),
    });
  if (day.type === "holiday") return t("common.holiday");
  if (day.type === "break") return t("settings.academicCalendar.break");
  return t("settings.academicCalendar.noClasses");
}

/** Official rows need no mark; only personal and estimated ones say so. */
const ORIGIN_NOTE: Partial<Record<CalendarOrigin, MessageKey>> = {
  changed: "settings.academicCalendar.changedByYou",
  own: "settings.academicCalendar.addedByYou",
  estimated: "settings.academicCalendar.estimated",
};

export function AcademicCalendarSettings({
  data,
  mutate,
  notify,
  readOnly,
  refreshReferences,
  saveProfile,
  back,
}: {
  data: Workspace;
  mutate: (intent: WorkspaceIntent) => Promise<unknown>;
  notify: (message: string) => void;
  readOnly: boolean;
  /** Whether this shell can ask Core to check the reference data now. */
  refreshReferences?: boolean;
  saveProfile: (
    shown: AcademicProfile,
    edited: AcademicProfile,
  ) => Promise<unknown>;
  back: () => void;
}) {
  const sync = useSync();
  const now = useClock();
  const locale = data.settings.locale;
  const subscription = useSubscriptionViews().value?.calendar;
  const followedYear =
    subscription?.year ?? Number(data.selectedTerm.slice(0, 4));
  const [year, setYear] = useState(Number(data.selectedTerm.slice(0, 4)));
  const initializedYear = useRef(false);
  useEffect(() => {
    if (initializedYear.current || subscription?.year == null) return;
    initializedYear.current = true;
    setYear(subscription.year);
  }, [subscription?.year]);
  const [editing, setEditing] = useState<Editing | null>(null);
  const form = useForm<Draft>({
    initialValues: blank,
    validate: {
      // The calendar editor has always rejected years below 0100.
      date: (date) =>
        (!isCivilDate(date) || date < "0100-01-01") && t("forms.required"),
      replacementDay: (day, { type }) =>
        type === "replacement" && !day && t("forms.required"),
      label: isNotEmpty(t("forms.required")),
    },
  });
  const draft = form.values;
  const [showPast, setShowPast] = useState(false);
  const view = useScheduleQuery({
    kind: "academicYear",
    year,
  }).value ?? {
    year,
    quarters: [],
    days: [],
    importantDates: [],
    published: false,
  };
  const yearIndex = useScheduleQuery({
    kind: "academicYears",
    date: tokyoDate(new Date(now)),
    selectedYear: year,
  }).value;
  const years = [...new Set(yearIndex?.years ?? [followedYear, year])].sort(
    (a, b) => b - a,
  );

  // Core decides the calendar's status; the button follows its check.
  const calendar = sync.references.find((row) => row.kind === "calendar");
  const state = calendar?.status.state ?? { kind: "never-checked" as const };
  const busy = state.kind === "checking";
  const checkNow = () => refresh({ kind: "references" });
  const checkButton = refreshReferences && year === followedYear && (
    <Button
      variant="subtle"
      size="compact-xs"
      disabled={busy}
      onClick={checkNow}
    >
      {busy
        ? t("settings.academicCalendar.checking")
        : t("settings.academicCalendar.checkNow")}
    </Button>
  );
  // Only problems are worth a line; a healthy official calendar says nothing.
  const status =
    year !== followedYear ? (
      !view.published && (
        <Notice tone="neutral" mb="space6">
          {t("settings.academicCalendar.noOfficialCalendarSavedFor", { year })}
        </Notice>
      )
    ) : state.kind === "failed" ? (
      <Notice tone="danger" role="status" mb="space6" action={checkButton}>
        {t("settings.academicCalendar.couldNotUpdateTheOfficial")}{" "}
        <Text component="span" size="xs" c="muted">
          {labelText(state.failure.reason)}
        </Text>
      </Notice>
    ) : (
      !view.published &&
      state.kind !== "off" && (
        <Notice tone="warn" role="status" mb="space6" action={checkButton}>
          {state.kind === "current"
            ? t("settings.academicCalendar.theOfficialCalendarForYear", {
                year,
              })
            : t("settings.academicCalendar.theOfficialCalendarHasNot")}
        </Notice>
      )
    );

  const save = async (draft: Draft) => {
    if (readOnly || !editing) return;
    const values = {
      ...draft,
      label: draft.label.trim(),
      replacementDay:
        draft.type === "replacement" ? draft.replacementDay : undefined,
    };
    try {
      await mutate({
        kind: "saveCalendarException",
        draft: values,
        editing: editing.row,
      });
      setEditing(null);
      notify(t("settings.academicCalendar.calendarSaved"));
    } catch (error) {
      appNotify.error(error);
    }
  };
  const remove = async (exception: EditedRow, revertsChange: boolean) => {
    if (readOnly || !editing) return;
    const { date, label } = draft;
    const confirmed = await confirmAction(
      revertsChange
        ? t("settings.academicCalendar.useOfficialConfirm", { date })
        : t("settings.academicCalendar.deleteDayConfirm", { date, label }),
      revertsChange
        ? t("settings.academicCalendar.useOfficial")
        : t("common.delete"),
    );
    if (!confirmed) return;
    try {
      await mutate({ kind: "deleteCalendarException", exception });
      setEditing(null);
    } catch (error) {
      appNotify.error(error);
    }
  };
  const open = (next: Editing, values: Draft) => {
    form.setValues(values);
    setEditing(next);
  };
  const beginEdit = ({ exception, ...day }: CalendarDayView) =>
    exception
      ? open(
          { row: editedRow(exception), fixedDate: day.origin === "changed" },
          {
            date: day.date,
            type: exception.type,
            replacementDay: exception.replacementDay,
            label: exception.label,
          },
        )
      : open(
          { fixedDate: true },
          {
            date: day.date,
            type: day.type === "holiday" ? "no-class" : day.type,
            replacementDay: day.replacementDay,
            label: day.label,
          },
        );

  const editingException = editing?.row
    ? view.days.find((day) => day.exception?.id === editing.row?.id)
    : undefined;
  const revertsChange = editingException?.origin === "changed";
  const editor = editing && !readOnly && (
    <InlineEditor
      saving={form.submitting}
      onSubmit={form.onSubmit(save, focusFirstError)}
      onCancel={() => setEditing(null)}
      secondary={
        editing.row &&
        editingException && (
          <Button
            variant="subtle"
            color={revertsChange ? undefined : "danger"}
            disabled={form.submitting}
            onClick={() => void remove(editing.row!, revertsChange)}
          >
            {revertsChange
              ? t("settings.academicCalendar.useOfficial")
              : t("common.delete")}
          </Button>
        )
      }
    >
      <SimpleGrid cols={2} spacing="space6" verticalSpacing="space5">
        <TextInput
          label={t("common.date")}
          required
          type="date"
          disabled={editing.fixedDate}
          {...form.getInputProps("date")}
        />
        <Select
          label={t("settings.academicCalendar.whatHappens")}
          {...form.getInputProps("type")}
          onChange={(value) => {
            const type = value as Draft["type"];
            form.setValues({
              type,
              replacementDay:
                type === "replacement" ? draft.replacementDay || 1 : undefined,
            });
          }}
          data={[
            {
              value: "no-class",
              label: t("settings.academicCalendar.noClasses"),
            },
            {
              value: "replacement",
              label: t("settings.academicCalendar.anotherDaysTimetable"),
            },
            { value: "break", label: t("settings.academicCalendar.break") },
          ]}
        />
        {draft.type === "replacement" && (
          <Select
            label={t("settings.academicCalendar.useTheTimetableOf")}
            {...form.getInputProps("replacementDay")}
            value={String(draft.replacementDay ?? "")}
            onChange={(value) =>
              form.setFieldValue("replacementDay", Number(value))
            }
            data={[1, 2, 3, 4, 5, 6].map((day) => ({
              value: String(day),
              label: weekdayName(day, locale),
            }))}
          />
        )}
      </SimpleGrid>
      <TextInput
        label={t("settings.academicCalendar.name")}
        required
        placeholder={t("settings.academicCalendar.exampleName")}
        {...form.getInputProps("label")}
      />
    </InlineEditor>
  );

  const today = tokyoDate(new Date(now));
  const past = view.days.filter((day) => day.date < today);
  const days = showPast ? view.days : view.days.slice(past.length);
  const editingKey = (day: CalendarDayView) =>
    editing !== null &&
    (day.exception
      ? editing.row?.id === day.exception.id
      : !editing.row && editing.fixedDate && draft.date === day.date);

  return (
    <>
      <SettingsHeader
        back={{ title: "settings.academicCalendar.study", open: back }}
        title="settings.academicCalendar.academicCalendar"
        actions={
          years.length > 1 && (
            <Select
              aria-label={t("common.academicYear")}
              value={String(year)}
              onChange={(value) => {
                setYear(Number(value));
                setEditing(null);
                setShowPast(false);
              }}
              data={years.map((item) => ({
                value: String(item),
                label: t("timetable.academicYear", { year: item }),
              }))}
            />
          )
        }
      />
      {status}
      <QuarterSettings
        key={year}
        view={view}
        profile={data.academicProfile}
        save={saveProfile}
        notify={notify}
        readOnly={readOnly}
        locale={locale}
      />
      <SettingsGroup
        id="days"
        title="settings.academicCalendar.classDays"
        footer={
          readOnly
            ? t("settings.academicCalendar.changeClassDaysInThe")
            : undefined
        }
      >
        {!readOnly && (
          <Button
            variant="subtle"
            mb="space2"
            disabled={editing !== null && !editing.row && !editing.fixedDate}
            onClick={() => open({}, blank)}
          >
            ＋ {t("settings.academicCalendar.addADay")}
          </Button>
        )}
        {editing !== null && !editing.row && !editing.fixedDate && editor}
        <Stack gap={0}>
          {view.days.length === 0 && (
            <EmptyState
              size="sm"
              icon={<CalendarDays />}
              description={t("settings.academicCalendar.noHolidaysOrMakeUp")}
            />
          )}
          {past.length > 0 && (
            <Button
              variant="subtle"
              mr="auto"
              mb="space2"
              onClick={() => setShowPast((value) => !value)}
            >
              {showPast
                ? t("settings.academicCalendar.hidePastDays")
                : t("settings.academicCalendar.showPastDays")}
            </Button>
          )}
          {days.map((day) => {
            const open = editingKey(day);
            const note = ORIGIN_NOTE[day.origin];
            const row = {
              leftSection: (
                <Text
                  component="time"
                  dateTime={day.date}
                  display="block"
                  w={112}
                  size="sm"
                  lh="inherit"
                  c="muted"
                  style={{ fontVariantNumeric: "tabular-nums" }}
                >
                  {formatDay(day.date, locale, { weekday: "short" })}
                </Text>
              ),
              label: day.label,
              description: [
                describe(day, locale),
                note && t(note),
                day.official &&
                  t("settings.academicCalendar.officialLabel", {
                    label: day.official.label,
                  }),
              ]
                .filter(Boolean)
                .join(" · "),
            };
            return (
              <Fragment key={day.date}>
                {readOnly ? (
                  <NavLink component="div" {...row} />
                ) : (
                  <NavLink
                    component="button"
                    {...row}
                    active={open}
                    aria-expanded={open}
                    onClick={() => (open ? setEditing(null) : beginEdit(day))}
                  />
                )}
                {open && editor}
              </Fragment>
            );
          })}
        </Stack>
      </SettingsGroup>
      <SettingsGroup id="important-dates" title="today.importantDates">
        {view.importantDates.length === 0 ? (
          <EmptyState
            size="sm"
            icon={<CalendarDays />}
            description={t("settings.academicCalendar.noImportantDatesForThis")}
          />
        ) : (
          <DataList>
            {view.importantDates.map((row) => (
              <DataList.Item key={row.id}>
                <DataList.ItemLabel>
                  <time dateTime={row.startDate}>
                    {formatDay(row.startDate, locale)}
                    {row.endDate !== row.startDate &&
                      ` – ${formatDay(row.endDate, locale)}`}
                  </time>
                </DataList.ItemLabel>
                <DataList.ItemValue>
                  {row.label || row.category}
                </DataList.ItemValue>
              </DataList.Item>
            ))}
          </DataList>
        )}
      </SettingsGroup>
    </>
  );
}
