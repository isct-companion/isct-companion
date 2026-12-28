import { ChevronDown } from "lucide-react";
import { Button, Paper, Popover, Text, VisuallyHidden } from "@mantine/core";
import { useState } from "react";
import { SyncRing, progressLabel } from "../../components/PullRing";
import type { PageProgress } from "../../platform/sync";
import i18n, { t, intlLocale, type MessageKey } from "../../i18n";
import { formatTimestamp } from "../../lib/civil-date";
import type { GpaSummary } from "../../lib/model";
import type { SchoolPageAvailability } from "../../generated/persistence";
import styles from "./courses.module.scss";

const SCOPES: { scope: GpaSummary["scope"]; label: MessageKey }[] = [
  { scope: "all", label: "courses.all" },
  { scope: "liberal-arts", label: "courses.liberalArts" },
  { scope: "major", label: "courses.major" },
];
const fixed = (value: number | undefined, digits: number) =>
  value === undefined ? "—" : value.toFixed(digits);

/** Credits and GPA behind a button: grades are rendered only once asked for. */
export function AcademicSummary({
  summaries,
  termCredits,
  progress = null,
  availability,
  refresh,
  openOfficial,
}: {
  summaries: GpaSummary[];
  termCredits: number;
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
  return (
    <Popover
      position="bottom-end"
      width={300}
      opened={opened}
      onChange={setOpened}
      trapFocus
    >
      <Popover.Target>
        <Button
          size="xs"
          variant="subtle"
          rightSection={
            <ChevronDown size={14} strokeWidth={1.75} aria-hidden />
          }
          onClick={() => setOpened((value) => !value)}
        >
          {t("courses.academicSummary")}
        </Button>
      </Popover.Target>
      {/* Focus goes to the panel, not its first control, so nothing is
          pressed by accident. */}
      <Popover.Dropdown p={0} data-autofocus>
        {opened && (
          <Paper
            component="section"
            className={styles.academicPanel}
            aria-label={t("courses.academicSummary")}
          >
            <header>
              <h2>{t("courses.academicSummary")}</h2>
            </header>
            <div className={styles.academicTermCredits}>
              <span>{t("courses.thisQuarter")}</span>
              <b>
                {termCredits} <small>{t("common.creditsUnit")}</small>
              </b>
            </div>
            <Text size="xs" c="muted">
              {t("courses.creditsForMultiQuarterCourses")}
            </Text>
            <div className={styles.academicGradeDetails}>
              {unavailable && (
                <div className={styles.academicAvailability} role="status">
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
                  <caption>
                    <VisuallyHidden>
                      {t("courses.gradesFromWeb")}
                    </VisuallyHidden>
                  </caption>
                  <thead>
                    <tr>
                      <th scope="col">{t("courses.scope")}</th>
                      <th scope="col">GPA</th>
                      <th scope="col" title={t("courses.gradePointTotalHint")}>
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
              <Button size="compact-xs" variant="subtle" onClick={openOfficial}>
                {t("syncStatus.source.kyomu")} ›
              </Button>
              {refresh && (
                <Button
                  size="compact-xs"
                  variant="light"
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
  );
}
