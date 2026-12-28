import type {
  CreatedWorkspace,
  HandInLimits,
} from "../../generated/persistence";
import { useCallback, useRef, useState } from "react";
import { t } from "../../i18n";
import { useFileDrop } from "../../hooks/use-file-drop";
import { fileSize } from "./file-row";
import { LmsIcon } from "./LmsIcon";
import {
  dropHandInFiles,
  pickHandInFiles,
  readHandInLimits,
} from "./assignment-workspace";
import styles from "./lms.module.scss";
import { Button, Group, Text } from "@mantine/core";

function formatLimits(limits: HandInLimits): string {
  const parts: string[] = [];
  if (limits.maxFiles > 0) {
    parts.push(t("handIn.limitMaxFiles", { count: limits.maxFiles }));
  }
  if (limits.maxFileBytes > 0) {
    parts.push(
      t("handIn.limitMaxSize", { size: fileSize(limits.maxFileBytes) }),
    );
  }
  // A line may break between limits, not inside "250 MB".
  const whole = parts.map((part) => part.replaceAll(" ", "\u00a0"));
  const types = limits.fileTypes.filter((entry) => entry && entry !== "*");
  if (types.length > 0) {
    whole.push(types.join(", "));
  }
  return whole.join("\u00a0· ");
}

/** Takes files, dropped or chosen, into the assignment's `submit/`. */
export function HandInDrop({
  assignmentId,
  busy,
  add,
}: {
  assignmentId: string;
  busy: boolean;
  add: (files: () => Promise<CreatedWorkspace | null>) => void;
}) {
  const [limits, setLimits] = useState<HandInLimits | null>(null);
  const limitsAsked = useRef(false);
  const area = useRef<HTMLDivElement>(null);

  const requestLimits = useCallback(() => {
    if (limitsAsked.current) return;
    limitsAsked.current = true;
    // Shown for reference only: a failed read is asked again on the next visit.
    readHandInLimits(assignmentId)
      .then(setLimits)
      .catch(() => (limitsAsked.current = false));
  }, [assignmentId]);

  const over = useFileDrop(area, !busy, requestLimits, (files) =>
    add(() => dropHandInFiles(assignmentId, files)),
  );
  const limitLine = limits ? formatLimits(limits) : "";

  return (
    <div
      ref={area}
      className={styles.lmsHandInDrop}
      data-drag={over || undefined}
      onPointerEnter={requestLimits}
      onFocus={requestLimits}
    >
      <Group gap="space4">
        <LmsIcon name="upload" />
        <div className={styles.lmsHandInText}>
          <Text size="sm" lh={1.35}>
            {t("handIn.dropFiles")}
          </Text>
          {limitLine && (
            <Text size="xs" lh={1.35} c="muted">
              {limitLine}
            </Text>
          )}
        </div>
        <Button
          variant="default"
          disabled={busy}
          onClick={() => add(() => pickHandInFiles(assignmentId))}
        >
          {t("handIn.chooseFiles")}
        </Button>
      </Group>
    </div>
  );
}
