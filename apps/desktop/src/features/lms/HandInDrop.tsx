import { useCallback, useEffect, useRef, useState } from "react";
import type { DragEvent } from "react";
import { Progress } from "../../components/ui";
import { useSubmissionGuard } from "../../components/use-submission-guard";
import { t } from "../../i18n";
import { fileSize } from "./file-row";
import { LmsIcon } from "./LmsIcon";
import {
  handInDropped,
  openPreparedHandIn,
  pickHandInFiles,
  readHandInLimits,
  type HandInLimits,
  type PreparedHandIn,
} from "./assignment-workspace";

function hasFiles(event: DragEvent): boolean {
  return Array.from(event.dataTransfer.types).includes("Files");
}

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

/**
 * Direct desktop hand-in area: drop files or choose them with the native
 * dialog to upload straight into the assignment's LMS draft area.
 *
 * Hand-written rather than react-dropzone: its file selector traverses
 * dropped folders and flattens them, whereas we must refuse folders.
 */
export function HandInDrop({
  assignmentId,
  submit,
}: {
  assignmentId: string;
  submit: (preparedUrl?: string) => void;
}) {
  const [limits, setLimits] = useState<HandInLimits | null>(null);
  const limitsAskedRef = useRef(false);
  const [dragOver, setDragOver] = useState(false);
  const dragDepthRef = useRef(0);
  const [progress, setProgress] = useState<number | null>(null);
  const abortRef = useRef<AbortController | null>(null);
  const { busy, error, run } = useSubmissionGuard();

  useEffect(
    () => () => {
      abortRef.current?.abort();
      abortRef.current = null;
    },
    [],
  );

  const requestLimits = useCallback(() => {
    if (limitsAskedRef.current) return;
    limitsAskedRef.current = true;
    // Shown for reference only: a failed read is asked again on the next visit.
    readHandInLimits(assignmentId)
      .then(setLimits)
      .catch(() => (limitsAskedRef.current = false));
  }, [assignmentId]);

  const runHandIn = (
    work: (signal: AbortSignal) => Promise<PreparedHandIn | null | undefined>,
  ) =>
    void run(async () => {
      const controller = new AbortController();
      abortRef.current = controller;
      try {
        openPreparedHandIn(
          await work(controller.signal),
          controller.signal,
          submit,
        );
      } finally {
        if (abortRef.current === controller) abortRef.current = null;
      }
    });

  const choose = () =>
    runHandIn(() => pickHandInFiles(assignmentId, t("handIn.chooseFiles")));

  const onDragEnter = (event: DragEvent<HTMLDivElement>) => {
    if (!hasFiles(event)) return;
    event.preventDefault();
    dragDepthRef.current += 1;
    setDragOver(true);
    requestLimits();
  };

  const onDragOver = (event: DragEvent<HTMLDivElement>) => {
    if (!hasFiles(event)) return;
    event.preventDefault();
    event.dataTransfer.dropEffect = "copy";
  };

  const onDragLeave = (event: DragEvent<HTMLDivElement>) => {
    if (!hasFiles(event)) return;
    dragDepthRef.current = Math.max(0, dragDepthRef.current - 1);
    if (dragDepthRef.current === 0) setDragOver(false);
  };

  const onDrop = (event: DragEvent<HTMLDivElement>) => {
    if (!hasFiles(event)) return;
    event.preventDefault();
    dragDepthRef.current = 0;
    setDragOver(false);

    // Read entries synchronously in the drop handler before any async work.
    const items = Array.from(event.dataTransfer.items ?? []);
    const folder = items.some((item) => item.webkitGetAsEntry?.()?.isDirectory);
    const files =
      items.length > 0
        ? items
            .filter((item) => item.kind === "file")
            .map((item) => item.getAsFile())
            .filter((file): file is File => file !== null)
        : Array.from(event.dataTransfer.files);
    if (!folder && files.length === 0) return;

    runHandIn(async (signal) => {
      if (folder) throw new Error(t("handIn.folderRefused"));
      setProgress(0);
      try {
        return await handInDropped(assignmentId, files, signal, setProgress);
      } finally {
        setProgress(null);
      }
    });
  };

  const limitLine = limits ? formatLimits(limits) : "";

  return (
    <div className="lmsHandInWrap">
      <div
        className="lmsHandInDrop"
        data-drag={dragOver || undefined}
        onPointerEnter={requestLimits}
        onFocus={requestLimits}
        onDragEnter={onDragEnter}
        onDragOver={onDragOver}
        onDragLeave={onDragLeave}
        onDrop={onDrop}
      >
        {progress !== null ? (
          <div className="lmsHandInProgress">
            <div className="lmsHandInProgressRow">
              <span>{t("handIn.preparing")}</span>
              <button type="button" onClick={() => abortRef.current?.abort()}>
                {t("common.cancel")}
              </button>
            </div>
            <Progress value={progress} size="sm" />
          </div>
        ) : (
          <div className="lmsHandInRow">
            <LmsIcon name="upload" size={16} />
            <div className="lmsHandInText">
              <span>{t("handIn.dropFiles")}</span>
              {limitLine && <p className="lmsHandInLimits">{limitLine}</p>}
            </div>
            <button type="button" disabled={busy} onClick={choose}>
              {t("handIn.chooseFiles")}
            </button>
          </div>
        )}
      </div>
      {error && (
        <p className="lmsWorkspaceError" role="alert">
          {error}
        </p>
      )}
    </div>
  );
}
