import { useCallback, useRef, useState } from "react";
import { useSubmissionGuard } from "../../components/use-submission-guard";
import { t } from "../../i18n";
import { useFileDrop } from "../../platform/use-file-drop";
import { fileSize } from "./file-row";
import { LmsIcon } from "./LmsIcon";
import {
  dropHandInFiles,
  pickHandInFiles,
  readHandInLimits,
  type HandInLimits,
} from "./assignment-workspace";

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

/** Takes files, dropped or chosen, into the assignment's LMS draft. */
export function HandInDrop({
  assignmentId,
  submit,
}: {
  assignmentId: string;
  submit: (preparedUrl: string) => void;
}) {
  const [limits, setLimits] = useState<HandInLimits | null>(null);
  const limitsAsked = useRef(false);
  const area = useRef<HTMLDivElement>(null);
  const { busy, error, run } = useSubmissionGuard();

  const requestLimits = useCallback(() => {
    if (limitsAsked.current) return;
    limitsAsked.current = true;
    // Shown for reference only: a failed read is asked again on the next visit.
    readHandInLimits(assignmentId)
      .then(setLimits)
      .catch(() => (limitsAsked.current = false));
  }, [assignmentId]);

  const handIn = (prepare: (assignment: string) => Promise<string | null>) =>
    void run(async () => {
      const url = await prepare(assignmentId);
      if (url) submit(url);
    });
  const over = useFileDrop(area, requestLimits, () => handIn(dropHandInFiles));
  const limitLine = limits ? formatLimits(limits) : "";

  return (
    <div className="lmsHandInWrap">
      <div
        ref={area}
        className="lmsHandInDrop"
        data-drag={over || undefined}
        onPointerEnter={requestLimits}
        onFocus={requestLimits}
      >
        <div className="lmsHandInRow">
          <LmsIcon name="upload" size={16} />
          <div className="lmsHandInText">
            <span>{t("handIn.dropFiles")}</span>
            {limitLine && <p className="lmsHandInLimits">{limitLine}</p>}
          </div>
          <button
            type="button"
            disabled={busy}
            onClick={() => handIn(pickHandInFiles)}
          >
            {t("handIn.chooseFiles")}
          </button>
        </div>
      </div>
      {error && (
        <p className="lmsWorkspaceError" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}
