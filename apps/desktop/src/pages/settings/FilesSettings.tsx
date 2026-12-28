import { errorText } from "../../lib/error-text";
import { useState } from "react";
import { Button, Group, NumberInput, Text } from "@mantine/core";
import { confirmAction } from "../../components/confirm";
import { COURSE_FILE_POLICY } from "../../lib/course-file-policy";
import type { Workspace } from "../../lib/model";
import { Row, SettingsGroup, SettingsHeader } from "./parts";
import { CourseStorage } from "./CourseStorage";
import { t } from "../../i18n";
import { cleanWorkspaces } from "../../api/course-storage";

export function FilesSettings({
  data,
  update,
}: {
  data: Workspace;
  update: (f: (d: Workspace) => Workspace) => void;
}) {
  return (
    <>
      <SettingsHeader title="settings.files.courseFiles" />
      <SettingsGroup>
        <CourseStorage />
        <Row
          id="auto-download"
          title="settings.files.downloadNewFilesAutomatically"
          hint={t("settings.files.largerFilesWait")}
        >
          <NumberSetting
            value={
              data.settings.autoDownloadLimitMb ??
              COURSE_FILE_POLICY.autoDownloadLimitMb.default
            }
            min={COURSE_FILE_POLICY.autoDownloadLimitMb.min}
            max={COURSE_FILE_POLICY.autoDownloadLimitMb.max}
            suffix=" MB"
            onChange={(value) =>
              update((d) => {
                d.settings.autoDownloadLimitMb = value;
                return d;
              })
            }
          />
        </Row>
        <Row
          id="workspaces"
          group
          title="settings.files.assignmentWorkspaces"
          hint={t("settings.files.keptUntilYouDeleteThem")}
        >
          <CleanWorkspaces />
        </Row>
      </SettingsGroup>
    </>
  );
}

/** Workspaces hold the student's own work, so cleanup is manual and only takes month-old ones. */
function CleanWorkspaces() {
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState("");
  return (
    <Group gap="space5" wrap="nowrap">
      {result && (
        <Text size="sm" c="muted" role="status">
          {result}
        </Text>
      )}
      <Button
        variant="light"
        disabled={busy}
        onClick={async () => {
          if (
            !(await confirmAction(
              t("settings.files.deleteEveryWorkspaceUnchangedFor"),
              t("common.remove"),
            ))
          )
            return;
          setBusy(true);
          try {
            setResult(
              t("settings.files.removedCountWorkspaces", {
                count: await cleanWorkspaces(),
              }),
            );
          } catch (error) {
            setResult(errorText(error));
          } finally {
            setBusy(false);
          }
        }}
      >
        {t("settings.files.removeMonthOldWorkspaces")}
      </Button>
    </Group>
  );
}

/** Whole-number setting, saved once the field is left or Enter is pressed;
 * out-of-range input is clamped then. */
function NumberSetting({
  value,
  min,
  max,
  suffix,
  onChange,
}: {
  value: number;
  min: number;
  max: number;
  suffix: string;
  onChange: (value: number) => void;
}) {
  const [draft, setDraft] = useState<string | number>(value);
  // A value changed elsewhere (another device, a reset) replaces the draft,
  // adjusted while rendering as React recommends for state derived from props.
  const [shown, setShown] = useState(value);
  if (value !== shown) {
    setShown(value);
    setDraft(value);
  }
  const commit = () => {
    const next = Math.min(max, Math.max(min, Math.round(Number(draft)) || min));
    setDraft(next);
    if (next !== value) onChange(next);
  };
  return (
    <NumberInput
      w={96}
      hideControls
      allowDecimal={false}
      min={min}
      max={max}
      suffix={suffix}
      value={draft}
      onChange={setDraft}
      onBlur={commit}
      onKeyDown={(event) => {
        if (event.key === "Enter") commit();
      }}
    />
  );
}
