import { useState } from "react";
import { Ellipsis } from "lucide-react";
import { Menu, UiButton } from "../../components/ui";
import { notify } from "../../components/notifications/notify";
import type { CalendarExportScope } from "../../generated/persistence";
import { t } from "../../i18n";
import type { TermId } from "../../lib/model";
import { scheduleQuery } from "../../platform/core-query";
import { saveExportFile } from "../../platform/save-export";
import { wallNow } from "../../platform/use-clock";

/** What is done to a quarter now and then: a weekly event, an export. */
export function TimetableMenu({
  term,
  available,
  addEvent,
}: {
  term: TermId;
  /** The quarter has dates, so its classes can be exported. */
  available: boolean;
  addEvent?: () => void;
}) {
  const [exporting, setExporting] = useState(false);
  const title = t("common.exportICS");
  const canExport = available && !exporting;

  async function exportQuarter(scope: CalendarExportScope) {
    if (!canExport) return;
    setExporting(true);
    const suffix = scope === "courses-and-events" ? "-with-events" : "";
    try {
      await saveExportFile(
        `IsctCompanion-${term}${suffix}.ics`,
        () =>
          scheduleQuery<string>({
            kind: "quarterIcs",
            term,
            scope,
            generatedAt: new Date(wallNow()).toISOString(),
          }),
        notify.info,
      );
    } finally {
      setExporting(false);
    }
  }

  return (
    <Menu position="bottom-end">
      <Menu.Target>
        <UiButton
          aria-label={t("web.more")}
          title={t("web.more")}
          aria-busy={exporting}
        >
          <Ellipsis size={16} strokeWidth={1.75} aria-hidden />
        </UiButton>
      </Menu.Target>
      <Menu.Dropdown>
        {addEvent && (
          <Menu.Item onClick={addEvent}>{t("courses.weeklyEvent")}</Menu.Item>
        )}
        <Menu.Label>
          {title} · {term.replace("-", " ")}
        </Menu.Label>
        <Menu.Item
          disabled={!canExport}
          onClick={() => void exportQuarter("courses")}
        >
          {t("common.coursesOnly")}
        </Menu.Item>
        <Menu.Item
          disabled={!canExport}
          onClick={() => void exportQuarter("courses-and-events")}
        >
          {t("common.coursesWeeklyEvents")}
        </Menu.Item>
      </Menu.Dropdown>
    </Menu>
  );
}
