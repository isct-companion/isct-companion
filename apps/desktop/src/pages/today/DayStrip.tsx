import { useVirtualizer } from "@tanstack/react-virtual";
import { ChevronLeft, ChevronRight } from "lucide-react";
import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
} from "react";
import {
  blockHalves,
  dayShort,
  type Block,
} from "../../components/timetable/timetable";
import { ErrorBanner, Input, UiButton, cx } from "../../components/ui";
import { t } from "../../i18n";
import { addCivilDays, formatJst } from "../../lib/civil-date";
import {
  SessionButton,
  SessionDetail,
  clockLabel,
  type Sessions,
} from "./sessions";
import { useSidewaysScroll } from "./sideways-scroll";
import { mondayOf, useWeek } from "./use-week";

/** The width of a day (today.css draws it) and of a week, in pixels. */
const DAY = 168;
const WEEK = 7 * DAY;
/** Weeks the strip reaches on either side of this one: a year. */
const REACH = 52;

type Shared = {
  today: string;
  /** The day the page shows beside the strip. */
  date: string;
  choose: (date: string) => void;
  active: boolean;
  locale: string;
  sessions: Sessions;
};

/** Every day's classes side by side, scrolled sideways without an end. Opens
 * with today in the middle. What is due stays in the deadline chart and the
 * list beside the page. */
export function DayStrip(shared: Shared) {
  const { today, date, choose, locale } = shared;
  const host = useRef<HTMLDivElement>(null);
  const picker = useRef<HTMLInputElement>(null);
  const glideTo = useSidewaysScroll(host);
  const monday = mondayOf(today);
  const weeks = useVirtualizer({
    horizontal: true,
    count: 2 * REACH + 1,
    getScrollElement: () => host.current,
    estimateSize: () => WEEK,
    initialOffset: REACH * WEEK,
    overscan: 1,
    // React Activity may reveal the strip during a lifecycle commit.
    useFlushSync: false,
  });
  const middleOf = (day: string) =>
    REACH * WEEK +
    ((Date.parse(day) - Date.parse(monday)) / 86_400_000 + 0.5) * DAY -
    (host.current?.clientWidth ?? 0) / 2;
  // Also runs when the kept page is shown again.
  useLayoutEffect(() => {
    if (host.current) host.current.scrollLeft = middleOf(date);
  }, [today]); // eslint-disable-line react-hooks/exhaustive-deps
  const shown = useRef(date);
  useEffect(() => {
    if (shown.current === date) return;
    shown.current = date;
    glideTo(middleOf(date));
  }, [date]); // eslint-disable-line react-hooks/exhaustive-deps
  // The way back appears once today has left the strip's view.
  const [todayOut, setTodayOut] = useState(false);
  useEffect(() => {
    const element = host.current;
    if (!element) return;
    const check = () => {
      const centre = middleOf(today) + element.clientWidth / 2;
      setTodayOut(
        centre < element.scrollLeft ||
          centre > element.scrollLeft + element.clientWidth,
      );
    };
    check();
    element.addEventListener("scroll", check, { passive: true });
    return () => element.removeEventListener("scroll", check);
  }, [today]); // eslint-disable-line react-hooks/exhaustive-deps
  const away = todayOut || date !== today;
  const drawn = weeks.getVirtualItems();
  return (
    <section className="todaySection" data-today-section="days">
      <header>
        <h2>{t("today.dayByDay")}</h2>
        <div className="toolPill">
          <UiButton
            aria-label={t("today.previousDay")}
            onClick={() => choose(addCivilDays(date, -1))}
          >
            <ChevronLeft size={14} strokeWidth={1.75} aria-hidden />
          </UiButton>
          {/* The day in the app's own format; the system's date picker opens
              from it, since a date field shows the system's format. */}
          <span className="stripDate">
            <UiButton
              className="toolPillLabel"
              aria-label={t("common.date")}
              onClick={() => {
                try {
                  picker.current?.showPicker();
                } catch {
                  picker.current?.focus();
                }
              }}
            >
              {formatJst(date, locale, { date: true, weekday: "short" })}
            </UiButton>
            <Input
              ref={picker}
              type="date"
              tabIndex={-1}
              aria-hidden
              value={date}
              onChange={(event) =>
                event.target.value && choose(event.target.value)
              }
            />
          </span>
          <UiButton
            aria-label={t("today.nextDay")}
            onClick={() => choose(addCivilDays(date, 1))}
          >
            <ChevronRight size={14} strokeWidth={1.75} aria-hidden />
          </UiButton>
        </div>
        <UiButton
          className="textButton stripBack"
          inert={!away}
          onClick={() =>
            date === today ? glideTo(middleOf(today)) : choose(today)
          }
        >
          {t("timetable.backToToday")}
        </UiButton>
      </header>
      <div
        ref={host}
        className="dayStrip"
        role="group"
        aria-label={t("today.dayByDay")}
        style={{ "--day-width": `${DAY}px` } as CSSProperties}
      >
        <div
          className="dayStripWeeks"
          style={{
            width: weeks.getTotalSize(),
            paddingLeft: drawn[0]?.start,
          }}
        >
          {drawn.map(({ index }) => (
            <StripWeek
              key={index}
              monday={addCivilDays(monday, 7 * (index - REACH))}
              {...shared}
            />
          ))}
        </div>
      </div>
    </section>
  );
}

function StripWeek({ monday, ...shared }: Shared & { monday: string }) {
  const { today, date: chosen, choose, locale } = shared;
  const week = useWeek(monday, shared.active);
  return (
    <div className="stripWeek">
      {dayShort.map((label, offset) => {
        const date = addCivilDays(monday, offset);
        // Core leaves out a weekend with nothing on it; the strip has no gaps.
        const day = week.days?.find((item) => item.date === date);
        return (
          <section
            key={date}
            className={cx(
              "stripDay",
              date === today && "today",
              date < today && "past",
              date === chosen && "chosen",
            )}
            aria-label={formatJst(date, locale, {
              date: true,
              weekday: "long",
            })}
          >
            <UiButton
              className="stripPick"
              aria-pressed={date === chosen}
              onClick={() => choose(date)}
            >
              {t(date === today ? "common.today" : label)}{" "}
              {Number(date.slice(5, 7))}/{Number(date.slice(8))}
            </UiButton>
            {day?.calendarNotice && (
              <p className="dayNotice">{day.calendarNotice}</p>
            )}
            {offset === 0 && week.failed && (
              <ErrorBanner onRetry={week.retry} title={week.failed}>
                {t("today.scheduleLoadFailed")}
              </ErrorBanner>
            )}
            <StripDay
              blocks={(day?.occurrences ?? [])
                .flatMap(blockHalves)
                .map(({ block }) => block)}
              sessions={shared.sessions}
              tip={date === today}
            />
          </section>
        );
      })}
    </div>
  );
}

function StripDay({
  blocks,
  sessions,
  tip,
}: {
  blocks: readonly Block[];
  sessions: Sessions;
  /** Today's first class with a right-click menu carries its hint. */
  tip: boolean;
}) {
  const tipKey = tip
    ? blocks.find((block) => sessions.actions(block).length > 0)?.key
    : undefined;
  return blocks.map((block) => (
    <SessionButton
      key={block.key}
      block={block}
      sessions={sessions}
      tip={block.key === tipKey}
      className={cx("stripSession", block.kind)}
    >
      <b>{block.title}</b>
      <span className="stripMeta">
        <time>{clockLabel(block.startTime)}</time>
        <SessionDetail block={block} />
      </span>
    </SessionButton>
  ));
}
