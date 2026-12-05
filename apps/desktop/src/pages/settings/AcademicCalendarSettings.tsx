import { CalendarDays } from "lucide-react";
import {
  formatDay,
  formatJst,
  isCivilDate,
  tokyoDate,
} from "../../lib/civil-date";
import { useClock } from "../../platform/use-clock";
import { refresh } from "../../platform/sync-intents";
import { useSync } from "../../store/sync";
import { runsFor } from "../../platform/sync";
import { labelText } from "../../lib/sync-text";
import { notify as appNotify } from "../../components/notifications/notify";
import { confirmAction } from "../../components/confirm";
import { Fragment, useEffect, useRef, useState, type FormEvent } from "react";
import { t, type MessageKey } from "../../i18n";
import type { CalendarException, Workspace } from "../../lib/model";
import { editedRow } from "../../lib/workspace-intents";
import type { EditedRow } from "../../generated/persistence";
import {
  useScheduleQuery,
  type AcademicYearIndex,
  type AcademicYearCalendar,
  type CalendarDayView,
  type CalendarOrigin,
} from "../../platform/core-query";
import type { WorkspaceIntent } from "../../lib/workspace-intents";
import { UiButton, UiInput, UiSelect, EmptyState } from "../../components/ui";
import { SettingsGroup, SettingsHeader, Status } from "../../components/forms";
import { useSubscriptionViews } from "./subscription-status";

type Draft = Pick<
  CalendarException,
  "date" | "type" | "replacementDay" | "label"
>;
/** `row` is the exception as the editor opened on it; absent for a new one. */
type Editing = { row?: EditedRow; draft: Draft; fixedDate?: boolean };
const blank: Draft = { date: "", type: "no-class", label: "" };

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
  back,
}: {
  data: Workspace;
  mutate: (intent: WorkspaceIntent) => Promise<unknown>;
  notify: (message: string) => void;
  readOnly: boolean;
  /** Whether this shell can ask Core to check the reference data now. */
  refreshReferences?: boolean;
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
  const [showPast, setShowPast] = useState(false);
  const view = useScheduleQuery<AcademicYearCalendar>({
    kind: "academicYear",
    year,
  }).value ?? {
    year,
    quarters: [],
    days: [],
    importantDates: [],
    published: false,
  };
  const yearIndex = useScheduleQuery<AcademicYearIndex>({
    kind: "academicYears",
    date: tokyoDate(new Date(now)),
    selectedYear: year,
  }).value;
  const years = [...new Set(yearIndex?.years ?? [followedYear, year])].sort(
    (a, b) => b - a,
  );

  // Core runs the check; the button only follows the reference run.
  const busy = runsFor(sync, ["reference"]).some((run) => !run.held);
  const checkNow = () => refresh({ kind: "references" });
  const checkButton = refreshReferences && year === followedYear && (
    <UiButton className="textButton" disabled={busy} onClick={checkNow}>
      {busy
        ? t("settings.academicCalendar.checking")
        : t("settings.academicCalendar.checkNow")}
    </UiButton>
  );
  const subscriptionState = subscription?.state ?? {
    state: "pending" as const,
  };
  // Only problems are worth a line; a healthy official calendar says nothing.
  const status =
    year !== followedYear ? (
      !view.published && (
        <Status tone="idle">
          {t("settings.academicCalendar.noOfficialCalendarSavedFor", { year })}
        </Status>
      )
    ) : subscriptionState.state === "error" ? (
      <Status tone="error" action={checkButton}>
        {t("settings.academicCalendar.couldNotUpdateTheOfficial")}{" "}
        <small>{labelText(subscriptionState.reason)}</small>
      </Status>
    ) : (
      !view.published &&
      subscriptionState.state !== "off" && (
        <Status tone="warn" action={checkButton}>
          {subscriptionState.state === "current"
            ? t("settings.academicCalendar.theOfficialCalendarForYear", {
                year,
              })
            : t("settings.academicCalendar.theOfficialCalendarHasNot")}
        </Status>
      )
    );

  const own = data.exceptions.filter((row) => !row.deletedAt);
  const save = async (event: FormEvent) => {
    event.preventDefault();
    if (readOnly || !editing) return;
    const { draft } = editing;
    // The calendar editor has always rejected years below 0100.
    if (
      !isCivilDate(draft.date) ||
      draft.date < "0100-01-01" ||
      !draft.label.trim() ||
      (draft.type === "replacement" && !draft.replacementDay)
    )
      return notify(t("settings.academicCalendar.fillInTheDateType"));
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
    const { date, label } = editing.draft;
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
  const beginEdit = (day: CalendarDayView) =>
    setEditing(
      day.exception
        ? {
            row: editedRow(day.exception),
            fixedDate: day.origin === "changed",
            draft: {
              date: day.date,
              type: day.exception.type,
              replacementDay: day.exception.replacementDay,
              label: day.exception.label,
            },
          }
        : {
            fixedDate: true,
            draft: {
              date: day.date,
              type: day.type === "holiday" ? "no-class" : day.type,
              replacementDay: day.replacementDay,
              label: day.label,
            },
          },
    );

  const editingException = editing?.row
    ? view.days.find((day) => day.exception?.id === editing.row?.id)
    : undefined;
  const editor = editing && !readOnly && (
    <form className="calendarEditor" onSubmit={save}>
      <label>
        {t("common.date")}
        <UiInput
          required
          type="date"
          disabled={editing.fixedDate}
          value={editing.draft.date}
          onChange={(event) =>
            setEditing({
              ...editing,
              draft: { ...editing.draft, date: event.target.value },
            })
          }
        />
      </label>
      <label>
        {t("settings.academicCalendar.whatHappens")}
        <UiSelect
          value={editing.draft.type}
          onChange={(value) => {
            const type = value as Draft["type"];
            setEditing({
              ...editing,
              draft: {
                ...editing.draft,
                type,
                replacementDay:
                  type === "replacement"
                    ? editing.draft.replacementDay || 1
                    : undefined,
              },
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
      </label>
      {editing.draft.type === "replacement" && (
        <label>
          {t("settings.academicCalendar.useTheTimetableOf")}
          <UiSelect
            value={editing.draft.replacementDay}
            onChange={(value) =>
              setEditing({
                ...editing,
                draft: {
                  ...editing.draft,
                  replacementDay: Number(value),
                },
              })
            }
            data={[1, 2, 3, 4, 5, 6].map((day) => ({
              value: String(day),
              label: weekdayName(day, locale),
            }))}
          />
        </label>
      )}
      <label className="wide">
        {t("settings.academicCalendar.name")}
        <UiInput
          required
          value={editing.draft.label}
          placeholder={t("settings.academicCalendar.exampleName")}
          onChange={(event) =>
            setEditing({
              ...editing,
              draft: { ...editing.draft, label: event.target.value },
            })
          }
        />
      </label>
      <div className="actions end wide">
        {editing.row && editingException && (
          <UiButton
            className="textButton"
            type="button"
            onClick={() =>
              void remove(editing.row!, editingException.origin === "changed")
            }
          >
            {editingException.origin === "changed"
              ? t("settings.academicCalendar.useOfficial")
              : t("common.delete")}
          </UiButton>
        )}
        <UiButton
          className="button"
          type="button"
          onClick={() => setEditing(null)}
        >
          {t("common.cancel")}
        </UiButton>
        <UiButton className="button primary" type="submit">
          {t("common.save")}
        </UiButton>
      </div>
    </form>
  );

  const today = tokyoDate(new Date(now));
  const past = view.days.filter((day) => day.date < today);
  const days = showPast ? view.days : view.days.slice(past.length);
  const editingKey = (day: CalendarDayView) =>
    editing !== null &&
    (day.exception
      ? editing.row?.id === day.exception.id
      : !editing.row && editing.fixedDate && editing.draft.date === day.date);

  return (
    <>
      <UiButton className="textButton settingsBack" onClick={back}>
        ‹ {t("settings.academicCalendar.study")}
      </UiButton>
      <SettingsHeader
        title="settings.academicCalendar.academicCalendar"
        actions={
          years.length > 1 && (
            <UiSelect
              aria-label={t("common.academicYear")}
              value={year}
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
      <SettingsGroup title="settings.academicCalendar.quarters">
        <div className="quarterGrid" data-setting="quarters">
          {view.quarters.map((quarter) => (
            <div key={quarter.quarter}>
              <b>{quarter.quarter}</b>
              <span>
                {formatDay(quarter.from, locale)} –{" "}
                {formatDay(quarter.to, locale)}
              </span>
              {ORIGIN_NOTE[quarter.origin] && (
                <small>{t(ORIGIN_NOTE[quarter.origin]!)}</small>
              )}
            </div>
          ))}
        </div>
      </SettingsGroup>
      <SettingsGroup
        title="settings.academicCalendar.classDays"
        footer={
          readOnly
            ? t("settings.academicCalendar.changeClassDaysInThe")
            : undefined
        }
      >
        {!readOnly && (
          <div className="actions calendarAdd">
            <UiButton
              className="textButton"
              disabled={editing !== null && !editing.row && !editing.fixedDate}
              onClick={() => setEditing({ draft: { ...blank } })}
            >
              ＋ {t("settings.academicCalendar.addADay")}
            </UiButton>
          </div>
        )}
        {editing !== null && !editing.row && !editing.fixedDate && editor}
        <div data-setting="days" className="calendarDays">
          {view.days.length === 0 && (
            <EmptyState compact icon={CalendarDays}>
              {t("settings.academicCalendar.noHolidaysOrMakeUp")}
            </EmptyState>
          )}
          {past.length > 0 && (
            <UiButton
              className="textButton calendarPast"
              onClick={() => setShowPast((value) => !value)}
            >
              {showPast
                ? t("settings.academicCalendar.hidePastDays")
                : t("settings.academicCalendar.showPastDays")}
            </UiButton>
          )}
          {days.map((day) => {
            const open = editingKey(day);
            const note = ORIGIN_NOTE[day.origin];
            const content = (
              <>
                <time dateTime={day.date}>
                  {formatDay(day.date, locale, { weekday: "short" })}
                </time>
                <span>
                  <b>{day.label}</b>
                  <small>
                    {[
                      describe(day, locale),
                      note && t(note),
                      day.official &&
                        t("settings.academicCalendar.officialLabel", {
                          label: day.official.label,
                        }),
                    ]
                      .filter(Boolean)
                      .join(" · ")}
                  </small>
                </span>
              </>
            );
            return (
              <Fragment key={day.date}>
                {readOnly ? (
                  <div className="calendarDay">{content}</div>
                ) : (
                  <button
                    type="button"
                    className={`calendarDay${open ? " open" : ""}`}
                    aria-expanded={open}
                    onClick={() => (open ? setEditing(null) : beginEdit(day))}
                  >
                    {content}
                  </button>
                )}
                {open && editor}
              </Fragment>
            );
          })}
        </div>
      </SettingsGroup>
      <SettingsGroup title="today.importantDates">
        <div data-setting="important-dates" className="calendarDays">
          {view.importantDates.length === 0 ? (
            <EmptyState compact icon={CalendarDays}>
              {t("settings.academicCalendar.noImportantDatesForThis")}
            </EmptyState>
          ) : (
            view.importantDates.map((row) => (
              <div className="calendarDay" key={row.id}>
                <time dateTime={row.startDate}>
                  {formatDay(row.startDate, locale)}
                  {row.endDate !== row.startDate &&
                    ` – ${formatDay(row.endDate, locale)}`}
                </time>
                <span>
                  <b>{row.label || row.category}</b>
                </span>
              </div>
            ))
          )}
        </div>
      </SettingsGroup>
    </>
  );
}
