import { MapPin } from "lucide-react";
import type { ReactNode } from "react";
import { primaryModifierName } from "../../platform/shortcuts";
import { nativeOs } from "../../api/desktop-bridge";
import { t, type MessageKey } from "../../i18n";
import { alternationLabel } from "../../lib/alternation";
import { periodsLabel } from "../../lib/periods";
import type { Alternation } from "../../lib/model";
import { Badge, UnstyledButton } from "@mantine/core";
import { ContextMenu, type MenuAction } from "../../components/ui";
import { GuideTip } from "../guide/guide";
import { zoomFrom } from "./course-zoom";
import { axisPosition, axisRows, nowPercent } from "../../lib/timetable-layout";
import { jstMinutes } from "../../lib/civil-date";
import type {
  GridSlot,
  SessionMark,
  TimetableAxis,
} from "../../generated/persistence";

export const dayNames: MessageKey[] = [
  "common.weekdayLong.monday",
  "common.weekdayLong.tuesday",
  "common.weekdayLong.wednesday",
  "common.weekdayLong.thursday",
  "common.weekdayLong.friday",
  "common.weekdayLong.saturday",
  "common.weekdayLong.sunday",
];

/** The three-letter names, in the order of `dayNames`. */
export const dayShort: MessageKey[] = [
  "common.weekday.mon",
  "common.weekday.tue",
  "common.weekday.wed",
  "common.weekday.thu",
  "common.weekday.fri",
  "common.weekday.sat",
  "common.weekday.sun",
];

/** A time the grid can place; a block without one is not drawn. */
export const CLOCK = /^\d{1,2}:\d{2}$/;
// Classes run Monday to Saturday; Sunday has no teaching slots to pick.
const SLOT_DAYS = 6;

export type Block = {
  key: string;
  id: string;
  kind: "course" | "event" | "exam";
  date?: string;
  termId?: string;
  title: string;
  subtitle?: string;
  roomLabel: string;
  startTime: string;
  endTime: string;
  color: string;
  conflict?: boolean;
  dim?: boolean;
  cancelled?: boolean;
  periods?: [number, number];
  conflictWith?: string[];
  overridden?: boolean;
  alternation?: Alternation;
  /** An exam block the user marked as a quiz. */
  quiz?: boolean;
  /** The published exam changed after the user corrected it. */
  sourceChanged?: boolean;
  roomEditable?: boolean;
  /** Core's usual rooms of the course, set on an exam held elsewhere. */
  usualRoom?: string | null;
  /** A course only planned for the block's quarter: drawn as an outline. */
  planned?: boolean | null;
  /** Core's place for the block on the period grid (`GridSlot`). */
  grid?: GridSlot | null;
  /** Core's current mark for the session menu; absent when it takes none. */
  mark?: SessionMark | null;
};

/** One entry of a block's right-click menu; `current` when the block
 * already is what the action sets. */
export type BlockAction = MenuAction;

export type DayColumn = {
  label: MessageKey;
  date?: string;
  isToday?: boolean;
  calendarNotice?: string;
  noClasses?: boolean;
  blocks: Block[];
};

/**
 * A shared 演習・実験 block as its two courses, exercise on the left, so
 * each half names and opens its own course. Other blocks stay whole.
 */
export function blockHalves(
  block: Block,
): { block: Block; side?: "left" | "right" }[] {
  const pair = block.alternation?.pair;
  if (pair?.length !== 2) return [{ block }];
  return pair.map((course, index) => ({
    block: {
      ...block,
      key: `${block.key}:${course.courseId}`,
      id: course.courseId,
      title: course.title,
      subtitle: course.code,
      roomLabel: course.roomLabel,
      color: course.color,
      startTime: course.startTime,
      endTime: course.endTime,
    },
    side: index ? "right" : "left",
  }));
}

export function WeekTimetable({
  days,
  axis,
  onSelect,
  selectedId,
  leadKeys,
  foot,
  compact,
  now,
  onSlot,
  onAddEvent,
  activeSlots,
  actionsFor,
  zoom,
}: {
  days: DayColumn[];
  axis?: TimetableAxis;
  onSelect?: (block: Block) => void;
  selectedId?: string;
  /** The class on now, or next, by its blocks' keys: drawn outlined in its
   * course's colour so the eye finds it in the week. */
  leadKeys?: ReadonlySet<string>;
  /** A row under the last period, with its name beside it and each day's
   * part (Today: the work due). */
  foot?: { label: string; cell: (column: DayColumn) => ReactNode };
  /** Blocks keep to a line of title and the room: a person who knows the
   * week reads a class by its colour and first characters. */
  compact?: boolean;
  /** The shell clock (`useClock`); draws the now line in the column marked
   * today, which the caller derives from the same instant. */
  now?: string;
  /** Clicking the free area of a teaching slot (day is 1 = Monday); `append` with ⌘/Ctrl. */
  onSlot?: (day: number, from: number, to: number, append: boolean) => void;
  /** Right-clicking a teaching slot offers a weekly event there. */
  onAddEvent?: (day: number, periods: [number, number]) => void;
  /** Slots to highlight, as `${day}:${from}-${to}`. */
  activeSlots?: ReadonlySet<string>;
  /** Right-click entries for a block; none leaves the native menu alone. */
  actionsFor?: (block: Block) => BlockAction[];
  /** A click on a class opens its course page, so the block morphs into
   * that page's title (`course-zoom`). */
  zoom?: boolean;
}) {
  const rows = axis ? axisRows(axis) : [];
  const nowOffset =
    now && axis ? nowPercent(axis, jstMinutes(new Date(now))) : undefined;
  // The right-click marks are invisible until someone is told: the tip
  // points at the first class drawn that has them.
  const tipBlock = actionsFor
    ? days
        .flatMap((column) => column.blocks.flatMap(blockHalves))
        .find(
          ({ block }) =>
            CLOCK.test(block.startTime) &&
            CLOCK.test(block.endTime) &&
            actionsFor(block).length > 0,
        )?.block.key
    : undefined;
  return (
    <div
      className={clsx(
        styles.tt,
        days.some((column) => column.calendarNotice) &&
          styles.hasCalendarNotice,
      )}
      data-compact={compact || undefined}
      style={
        {
          "--days": days.length,
          "--axis-rows": axis?.length ?? 0,
        } as React.CSSProperties
      }
    >
      <div
        className={styles.ttGrid}
        role="grid"
        aria-label={t("timetable.weeklyTimetable")}
      >
        <div className={styles.ttCorner} />
        {days.map((column) => {
          const head = (
            <div
              className={clsx(
                styles.ttHead,
                column.isToday && styles.today,
                column.noClasses && styles.noClasses,
              )}
              key={column.label}
            >
              <b>{t(dayShort[dayNames.indexOf(column.label)])}</b>
              {column.date && (
                <small title={column.date}>
                  {Number(column.date.slice(-2))}
                </small>
              )}
              {column.calendarNotice && (
                <span
                  className={styles.ttCalendarNotice}
                  title={column.calendarNotice}
                >
                  {column.calendarNotice}
                </span>
              )}
            </div>
          );
          return head;
        })}
        <div className={styles.ttAxis}>
          {rows.map((period) => {
            const position = period;
            return (
              <div
                className={clsx(period.isBreak && styles.lunch)}
                key={period.label}
                style={{
                  top: `${position.topPercent}%`,
                  height: `${position.heightPercent}%`,
                }}
              >
                <b>
                  {period.isBreak ? t("timetable.breakBand") : period.label}
                </b>
                {/* Start over end, like a printed timetable: the column is
                    too narrow for one "08:50–10:30" line. */}
                <small>{period.start}</small>
                <small>{period.end}</small>
              </div>
            );
          })}
        </div>
        {days.map((column, dayIndex) => (
          <div
            className={clsx(styles.ttCol, column.noClasses && styles.noClasses)}
            key={column.label}
          >
            {onSlot &&
              dayIndex < SLOT_DAYS &&
              rows
                .filter((period) => !period.isBreak)
                .map((period) => {
                  // The selection fills the same cell a class there fills.
                  const position = period;
                  const [from, to] = period.periods as readonly [
                    number,
                    number,
                  ];
                  const active = activeSlots?.has(
                    `${dayIndex + 1}:${from}-${to}`,
                  );
                  return (
                    <ContextMenu
                      key={`slot-${period.label}`}
                      actions={
                        onAddEvent
                          ? [
                              {
                                label: t("timetable.addWeeklyEventHere"),
                                run: () => onAddEvent(dayIndex + 1, [from, to]),
                              },
                            ]
                          : []
                      }
                    >
                      <UnstyledButton
                        className={clsx(styles.ttSlot, active && styles.active)}
                        aria-pressed={Boolean(active)}
                        aria-label={`${t(column.label)} ${period.label}`}
                        title={`${t("timetable.findCoursesAtThisTime")} · ${t(
                          "timetable.slotAppendHint",
                          { modifier: primaryModifierName(nativeOs()) },
                        )}`}
                        style={{
                          top: `${position.topPercent}%`,
                          height: `${position.heightPercent}%`,
                        }}
                        onClick={(event) =>
                          onSlot(
                            dayIndex + 1,
                            from,
                            to,
                            event.metaKey || event.ctrlKey,
                          )
                        }
                      />
                    </ContextMenu>
                  );
                })}
            {rows.map((period) => {
              const position = period;
              return (
                <i
                  className={period.isBreak ? styles.ttLunch : styles.ttRule}
                  key={period.label}
                  style={{
                    top: `${position.topPercent}%`,
                    height: period.isBreak
                      ? `${position.heightPercent}%`
                      : undefined,
                  }}
                />
              );
            })}
            {column.blocks.flatMap(blockHalves).map(({ block, side }) => {
              // A block without readable times is left out rather than breaking the page.
              if (
                !axis ||
                !CLOCK.test(block.startTime) ||
                !CLOCK.test(block.endTime)
              )
                return null;
              // Core snaps a block timed inside periods to the periods it
              // touches and gives overlapping blocks side-by-side lanes.
              const grid = block.grid;
              const position = axisPosition(
                axis,
                grid?.startTime ?? block.startTime,
                grid?.endTime ?? block.endTime,
              );
              const lanes = grid && grid.lanes > 1 ? grid : undefined;
              const snapped =
                grid &&
                (grid.startTime !== block.startTime ||
                  grid.endTime !== block.endTime);
              const cancelled = block.cancelled;
              const exam = block.kind === "exam" && !cancelled;
              const compactNotice = Boolean(snapped && block.usualRoom);
              const roomNotice = block.usualRoom
                ? t("timetable.notTheUsualRoom", { room: block.usualRoom })
                : undefined;
              const times = `${block.startTime}–${block.endTime}`;
              const summary = [
                block.title,
                block.subtitle,
                snapped ? times : (periodsLabel(block.periods) ?? times),
                block.roomLabel,
                roomNotice,
                block.sourceChanged &&
                  t("exam.thePublishedTimetableChangedAfter"),
              ]
                .filter(Boolean)
                .join(" · ");
              // The block's own title explains the mark: one hint per block,
              // none nested inside it.
              const sourceChanged = block.sourceChanged && (
                <span className={styles.ttSourceChanged}>!</span>
              );
              const button = (
                <UnstyledButton
                  className={clsx(
                    styles.ttBlock,
                    styles[block.kind],
                    block.dim && styles.dim,
                    block.planned && styles.planned,
                    cancelled && styles.cancelled,
                    block.quiz && styles.quiz,
                    compactNotice && styles.ttBlockCompactNotice,
                    selectedId === block.id && styles.selected,
                    leadKeys?.has(block.key) && styles.lead,
                  )}
                  style={
                    {
                      "--course": block.color,
                      // A 2px gutter keeps the card off the row rules.
                      top: `calc(${position.topPercent}% + 2px)`,
                      height: `calc(${position.heightPercent}% - 4px)`,
                      ...(side === "left" && { right: "calc(50% + 1px)" }),
                      ...(side === "right" && { left: "calc(50% + 1px)" }),
                      // Overlapping blocks share the column, 1px apart.
                      ...(lanes && {
                        left: `calc(${(lanes.lane / lanes.lanes) * 100}% + 1px)`,
                        right: `calc(${((lanes.lanes - lanes.lane - 1) / lanes.lanes) * 100}% + 1px)`,
                      }),
                    } as React.CSSProperties
                  }
                  title={summary}
                  aria-label={
                    compactNotice
                      ? [
                          t(block.quiz ? "common.quiz" : "common.exam"),
                          summary,
                          block.sourceChanged && t("common.timetableChanged"),
                        ]
                          .filter(Boolean)
                          .join(" · ")
                      : undefined
                  }
                  onClick={(event) => {
                    if (zoom && block.kind === "course")
                      zoomFrom(event.currentTarget);
                    onSelect?.(block);
                  }}
                >
                  {/* An exam or quiz says so before its title, so a short
                    block still reads as one. */}
                  {exam ? (
                    <b>
                      <span className={styles.ttExamTag}>
                        {t(block.quiz ? "common.quiz" : "common.exam")}
                      </span>
                      {sourceChanged}
                      {compactNotice && (
                        <MapPin className={styles.ttRoomNotice} aria-hidden />
                      )}
                      {block.title}
                    </b>
                  ) : (
                    <b>
                      {sourceChanged}
                      {block.title}
                    </b>
                  )}
                  {/* An exam can need its actual times and a room notice together. */}
                  {cancelled ? (
                    <small className={styles.ttRoom}>
                      {t("common.noClass")}
                    </small>
                  ) : snapped ? (
                    <small className={styles.ttRoom}>{times}</small>
                  ) : (
                    !block.usualRoom &&
                    block.roomLabel && (
                      <small className={styles.ttRoom}>{block.roomLabel}</small>
                    )
                  )}
                  {roomNotice && !compactNotice && (
                    <Badge
                      color="warn"
                      className={clsx(styles.ttRoom, styles.ttRoomElsewhere)}
                    >
                      {block.roomLabel}
                    </Badge>
                  )}
                  {block.alternation && (
                    <small className={styles.ttAlternation}>
                      {alternationLabel(block.alternation)}
                    </small>
                  )}
                  {block.subtitle && !compactNotice && (
                    <span className={styles.ttCode}>{block.subtitle}</span>
                  )}
                </UnstyledButton>
              );
              return (
                <ContextMenu
                  key={block.key}
                  actions={actionsFor?.(block) ?? []}
                >
                  {block.key === tipBlock ? (
                    <GuideTip
                      id="timetable-marks"
                      text="timetable.rightClickAClassTo"
                    >
                      {button}
                    </GuideTip>
                  ) : (
                    button
                  )}
                </ContextMenu>
              );
            })}
            {column.isToday && nowOffset !== undefined && (
              <i className={styles.ttNow} style={{ top: `${nowOffset}%` }} />
            )}
          </div>
        ))}
        {foot && (
          <>
            <div className={styles.ttFootLabel}>{foot.label}</div>
            {days.map((column) => (
              <div
                className={clsx(
                  styles.ttFoot,
                  column.noClasses && styles.noClasses,
                )}
                key={column.label}
              >
                {foot.cell(column)}
              </div>
            ))}
          </>
        )}
      </div>
    </div>
  );
}
import styles from "./timetable.module.scss";
import clsx from "clsx";
