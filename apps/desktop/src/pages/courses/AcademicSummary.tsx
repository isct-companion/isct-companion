import { ChevronDown } from "lucide-react";
import {
  Button,
  Group,
  Popover,
  Stack,
  Table,
  Text,
  Title,
  VisuallyHidden,
} from "@mantine/core";
import { useState } from "react";
import { SyncRing, progressLabel } from "../../components/PullRing";
import type { PageProgress } from "../../api/sync";
import i18n, { t, intlLocale, type MessageKey } from "../../i18n";
import { formatTimestamp } from "../../lib/civil-date";
import type { GpaSummary } from "../../lib/model";
import type { SchoolPageAvailability } from "../../generated/persistence";
import { Notice } from "../../components/ui";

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
          variant="subtle"
          rightSection={<ChevronDown size={14} aria-hidden />}
          onClick={() => setOpened((value) => !value)}
        >
          {t("courses.academicSummary")}
        </Button>
      </Popover.Target>
      {/* Focus goes to the panel, not its first control, so nothing is
          pressed by accident. */}
      <Popover.Dropdown p="space7" data-autofocus>
        {opened && (
          <Stack
            component="section"
            gap="space6"
            aria-label={t("courses.academicSummary")}
          >
            <Title order={2} size="h3">
              {t("courses.academicSummary")}
            </Title>
            <Group justify="space-between" align="baseline">
              <Text size="sm" c="muted">
                {t("courses.thisQuarter")}
              </Text>
              <Text size="xl" fw={700}>
                {termCredits}{" "}
                <Text component="span" size="xs" c="muted">
                  {t("common.creditsUnit")}
                </Text>
              </Text>
            </Group>
            <Text size="xs" c="muted">
              {t("courses.creditsForMultiQuarterCourses")}
            </Text>
            {unavailable && (
              <Notice tone="neutral">
                <Text inherit fw={600}>
                  {t("courses.thisGPAPageIsNot")}
                </Text>
                <Text size="xs" c="muted">
                  {all
                    ? t("courses.theValuesBelowWereRetained")
                    : availability.message}
                </Text>
              </Notice>
            )}
            {(!unavailable || all) && (
              <Table fz="xs" horizontalSpacing="space1" tabularNums>
                <caption>
                  <VisuallyHidden>{t("courses.gradesFromWeb")}</VisuallyHidden>
                </caption>
                <Table.Thead>
                  <Table.Tr>
                    <Table.Th scope="col">{t("courses.scope")}</Table.Th>
                    <Table.Th scope="col" ta="right">
                      GPA
                    </Table.Th>
                    <Table.Th
                      scope="col"
                      ta="right"
                      title={t("courses.gradePointTotalHint")}
                    >
                      {t("courses.gradePointTotal")}
                    </Table.Th>
                    <Table.Th scope="col" ta="right">
                      {t("courses.earned")}
                    </Table.Th>
                  </Table.Tr>
                </Table.Thead>
                <Table.Tbody>
                  {SCOPES.map(({ scope, label }) => {
                    const row = summaries.find((item) => item.scope === scope);
                    return (
                      <Table.Tr key={scope}>
                        <Table.Th scope="row">{t(label)}</Table.Th>
                        <Table.Td ta="right">{fixed(row?.gpa, 2)}</Table.Td>
                        <Table.Td ta="right">{fixed(row?.gpt, 2)}</Table.Td>
                        <Table.Td ta="right">
                          {row?.earnedCredits ?? "—"}
                        </Table.Td>
                      </Table.Tr>
                    );
                  })}
                </Table.Tbody>
              </Table>
            )}
            <Text size="xs" c="muted">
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
            </Text>
            <Group component="footer" justify="space-between" gap="space4">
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
            </Group>
          </Stack>
        )}
      </Popover.Dropdown>
    </Popover>
  );
}
