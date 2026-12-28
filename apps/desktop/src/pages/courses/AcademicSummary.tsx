import {
  Alert,
  Button,
  DisclosureChevron,
  Paper,
  Popover,
  Tag,
  Text,
  Tooltip,
} from "../../components/ui";
import { useState } from "react";
import { SyncRing, progressLabel } from "../../components/PullRing";
import type { PageProgress } from "../../platform/sync";
import i18n, { t, intlLocale, type MessageKey } from "../../i18n";
import { formatTimestamp } from "../../lib/civil-date";
import { creditCount, termQuarter, termYear } from "../../lib/academic";
import type { GpaSummary } from "../../lib/model";
import type {
  PlannedClass,
  QuarterPlan,
  SchoolPageAvailability,
} from "../../generated/persistence";

const SCOPES: { scope: GpaSummary["scope"]; label: MessageKey }[] = [
  { scope: "all", label: "courses.all" },
  { scope: "liberal-arts", label: "courses.liberalArts" },
  { scope: "major", label: "courses.major" },
];
const fixed = (value: number | undefined, digits: number) =>
  value === undefined ? "—" : value.toFixed(digits);
const sum = (quarters: QuarterPlan[], pick: (quarter: QuarterPlan) => number) =>
  quarters.reduce((total, quarter) => total + pick(quarter), 0);

/** Quarter credits stay visible; grades are rendered only after clicking Details. */
export function AcademicSummary({
  summaries,
  termCredits,
  term,
  year = [],
  attending = 0,
  unpaired = [],
  progress = null,
  availability,
  refresh,
  openOfficial,
}: {
  summaries: GpaSummary[];
  termCredits: number;
  /** The quarter on screen. */
  term: string;
  /** Core's year plan, quarter by quarter; empty until read. */
  year?: QuarterPlan[];
  /** The courses sat in on in the year, each once however many quarters
   * it meets in (Core's `YearPlan.attending`). */
  attending?: number;
  /** The year's wellness practical classes when one is left without a
   * pair; empty when they pair. */
  unpaired?: PlannedClass[];
  progress?: PageProgress;
  availability?: SchoolPageAvailability;
  refresh?: () => void;
  openOfficial: () => void;
}) {
  const all = summaries.find((item) => item.scope === "all");
  const unavailable = availability?.state === "unavailable";
  const availabilityChecked = availability
    ? formatTimestamp(availability.checkedAt, intlLocale(i18n.language))
    : undefined;
  const [opened, setOpened] = useState(false);
  const yearLabel = t("courses.planCredits.label", { year: termYear(term) });
  const yearCredits = sum(year, (quarter) => quarter.credits);
  const candidateCredits = sum(year, (quarter) => quarter.candidateCredits);
  const unpairedText = t("courses.planCredits.unpaired", {
    classes: unpaired
      .map((item) => `${termQuarter(item.termId)} ${item.title}`)
      .join(" · "),
  });
  return (
    <div className="academicSummaryTrigger">
      <span className="academicQuarterLabel">
        {/* On a narrow course page only the two numbers stay
            (`.timetableBar`). */}
        <span className="barFull">
          {t("courses.thisTerm")} <b>{termCredits}</b> {t("common.creditsUnit")}
          {year.length > 0 && (
            <>
              {" · "}
              {yearLabel} <b>{creditCount(yearCredits)}</b>
            </>
          )}
        </span>
        <Tooltip
          label={t("courses.planCredits.compactHint", {
            year: termYear(term),
          })}
        >
          <span className="barShort">
            {year.length > 0 ? (
              t("courses.planCredits.compact", {
                term: termCredits,
                year: creditCount(yearCredits),
              })
            ) : (
              <>
                <b>{termCredits}</b> {t("common.creditsUnit")}
              </>
            )}
          </span>
        </Tooltip>
        {unpaired.length > 0 && (
          <>
            {" "}
            <Tag
              tone="warn"
              component="button"
              title={unpairedText}
              onClick={() => setOpened(true)}
            >
              {t("courses.planCredits.unpairedTag")}
            </Tag>
          </>
        )}
      </span>
      <Popover
        position="bottom-end"
        withinPortal
        shadow="md"
        width={300}
        opened={opened}
        onChange={setOpened}
        focusOnOpen
      >
        <Popover.Target>
          <Button
            size="xs"
            variant="subtle"
            className="academicDetailsTrigger"
            onClick={() => setOpened((value) => !value)}
          >
            {t("courses.details")}
            <DisclosureChevron />
          </Button>
        </Popover.Target>
        <Popover.Dropdown style={{ padding: 0 }}>
          {opened && (
            <Paper
              component="section"
              className="academicPanel"
              aria-label={t("courses.academicSummary")}
            >
              <header>
                <h2>{t("courses.academicSummary")}</h2>
              </header>
              <div className="academicTermCredits">
                <span>{t("courses.thisQuarter")}</span>
                <b>
                  {termCredits} <small>{t("common.creditsUnit")}</small>
                </b>
              </div>
              <Text size="xs" c="dimmed">
                {t("courses.creditsForMultiQuarterCourses")}
              </Text>
              {year.length > 0 && (
                <section className="planCredits" aria-label={yearLabel}>
                  <b>{yearLabel}</b>
                  <ol>
                    {year.map((quarter) => (
                      <li
                        key={quarter.termId}
                        aria-current={quarter.termId === term || undefined}
                      >
                        <span>{termQuarter(quarter.termId)}</span>
                        <b className="num">{creditCount(quarter.credits)}</b>
                        {quarter.candidates > 0 && (
                          <small>
                            {t("courses.planCredits.candidates", {
                              credits: creditCount(quarter.candidateCredits),
                            })}
                          </small>
                        )}
                        {quarter.attending > 0 && (
                          <small>
                            {t("courses.planCredits.attending", {
                              count: quarter.attending,
                            })}
                          </small>
                        )}
                      </li>
                    ))}
                  </ol>
                  <span>
                    {t("courses.planCredits.total", {
                      credits: creditCount(yearCredits),
                    })}
                    {candidateCredits > 0 &&
                      ` · ${t("courses.planCredits.candidates", {
                        credits: creditCount(candidateCredits),
                      })}`}
                    {attending > 0 &&
                      ` · ${t("courses.planCredits.attending", {
                        count: attending,
                      })}`}
                  </span>
                  {unpaired.length > 0 && (
                    <Alert
                      tone="warn"
                      role="status"
                      title={t("courses.planCredits.unpairedTag")}
                    >
                      <div>{unpairedText}</div>
                      <small>{t("courses.planCredits.unpairedHint")}</small>
                    </Alert>
                  )}
                  <Text size="xs" c="dimmed">
                    {t("courses.planCredits.hint")}
                  </Text>
                </section>
              )}
              <div className="academicGradeDetails">
                {unavailable && (
                  <div className="academicAvailability" role="status">
                    <b>{t("courses.thisGPAPageIsNot")}</b>
                    <small>
                      {all
                        ? t("courses.theValuesBelowWereRetained")
                        : availability.message}
                    </small>
                  </div>
                )}
                {(!unavailable || all) && (
                  <table>
                    <caption className="uiVisuallyHidden">
                      {t("courses.gradesFromWeb")}
                    </caption>
                    <thead>
                      <tr>
                        <th scope="col">{t("courses.scope")}</th>
                        <th scope="col">GPA</th>
                        <th
                          scope="col"
                          title={t("courses.gradePointTotalHint")}
                        >
                          {t("courses.gradePointTotal")}
                        </th>
                        <th scope="col">{t("courses.earned")}</th>
                      </tr>
                    </thead>
                    <tbody>
                      {SCOPES.map(({ scope, label }) => {
                        const row = summaries.find(
                          (item) => item.scope === scope,
                        );
                        return (
                          <tr key={scope}>
                            <th scope="row">{t(label)}</th>
                            <td>{fixed(row?.gpa, 2)}</td>
                            <td>{fixed(row?.gpt, 2)}</td>
                            <td>{row?.earnedCredits ?? "—"}</td>
                          </tr>
                        );
                      })}
                    </tbody>
                  </table>
                )}
                <small>
                  {all
                    ? `${unavailable ? `${t("courses.previousFetch")}: ` : ""}${
                        formatTimestamp(
                          // The row keeps the time its content last changed;
                          // the page's own check says when it was last read.
                          unavailable
                            ? all.fetchedAt
                            : (availability?.checkedAt ?? all.fetchedAt),
                          intlLocale(i18n.language),
                        ) ?? t("courses.notFetchedYet")
                      }`
                    : unavailable
                      ? `${t("courses.checked")}: ${availabilityChecked ?? availability.checkedAt}`
                      : t("courses.notFetchedYet")}
                </small>
              </div>
              <footer>
                <Button
                  size="compact-xs"
                  variant="subtle"
                  onClick={openOfficial}
                >
                  {t("syncStatus.source.kyomu")} ›
                </Button>
                {refresh && (
                  <Button
                    size="compact-xs"
                    variant="default"
                    disabled={progress !== null}
                    leftSection={
                      progress !== null ? (
                        <SyncRing progress={progress} size={14} />
                      ) : undefined
                    }
                    onClick={refresh}
                  >
                    {progress !== null
                      ? progressLabel(progress)
                      : t("courses.refresh")}
                  </Button>
                )}
              </footer>
            </Paper>
          )}
        </Popover.Dropdown>
      </Popover>
    </div>
  );
}
