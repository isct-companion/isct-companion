import { useEffect, useEffectEvent, useRef, useState } from "react";
import { Button, ErrorBanner, Group, Modal, Progress, Stack, Text } from "./ui";
import type { MatrixScanOutline, MatrixVote } from "../generated/persistence";
import { openMatrixCamera } from "../platform/matrix-camera";
import { t } from "../i18n";
import "./matrix-camera.css";
import { CameraPreview } from "./CameraPreview";

export function MatrixCamera({
  onClose,
  onComplete,
  onProgress,
}: {
  onProgress: (progress: { cells: number; processing: boolean }) => void;
  onClose: () => void;
  onComplete: (cells: MatrixVote[]) => void;
}) {
  const [video, setVideo] = useState<HTMLVideoElement | null>(null);
  const [display, setDisplay] = useState<HTMLCanvasElement | null>(null);
  const complete = useRef(onComplete);
  complete.current = onComplete;
  const tellProgress = useEffectEvent(onProgress);
  const [outline, setOutline] = useState<MatrixScanOutline>();
  const [processing, setProcessing] = useState(false);
  const [progress, setProgress] = useState(0);
  const [readyCells, setReadyCells] = useState(0);
  const [error, setError] = useState<string>();
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    setError(undefined);
    setProcessing(false);
    setProgress(0);
    setReadyCells(0);
    setOutline(undefined);
    if (!video || !display) return;
    return openMatrixCamera(
      video,
      display,
      (next) => {
        setOutline(next.bounds ? { bounds: next.bounds } : undefined);
        setReadyCells(next.readyCells);
        setProcessing(next.phase !== "capturing");
        setProgress(
          next.totalSamples ? next.completedSamples / next.totalSamples : 0,
        );
        if (
          next.phase === "complete" &&
          next.cells.every((cell) => !cell.text)
        ) {
          setError(t("matrixCamera.noReadableLettersFoundCheck"));
          return;
        }
        if (next.phase === "complete") complete.current(next.cells);
      },
      (failure) => setError(failure.message),
    );
  }, [attempt, video, display]);
  useEffect(
    () => tellProgress({ cells: readyCells, processing }),
    [readyCells, processing],
  );
  // Activity hiding detaches video refs and restarts the capture effect.
  // Keep the preview mounted while native recognition finishes.
  return (
    <>
      <Modal
        opened={!processing}
        keepMounted
        onClose={onClose}
        title={t("matrixCamera.scanMatrixWithCamera")}
        size="xl"
      >
        <Stack gap="space-5">
          <Text size="sm">
            {t("settings.matrixCamera.keepTheMatrixFramedAnd")}
          </Text>
          <CameraPreview ref={setVideo} className="matrixCameraPreview">
            {/* Each analysed frame is drawn here with the outline fitted on
                it; the live video shows through until the first one. */}
            <canvas
              ref={setDisplay}
              aria-label={t("matrixCamera.matrixRecognitionOverlay")}
            />
          </CameraPreview>
          {error ? (
            <ErrorBanner>{error}</ErrorBanner>
          ) : (
            <Text size="sm" role="status">
              {outline
                ? t("settings.matrixCamera.recognizingMatrixCount70Cells", {
                    count: readyCells,
                  })
                : t("matrixCamera.pointTheCameraAtThe")}
            </Text>
          )}
          {/* Cancel left, the primary action right (the site convention). */}
          <Group justify="flex-end" gap="space-4">
            <Button variant="default" onClick={onClose}>
              {t("common.cancel")}
            </Button>
            {error && (
              <Button onClick={() => setAttempt((value) => value + 1)}>
                {t("common.tryAgain")}
              </Button>
            )}
          </Group>
        </Stack>
      </Modal>
      {processing && (
        <Stack gap="space-4" className="matrixCameraProcessing">
          <Text size="sm" role="status">
            {t("matrixCamera.processingMatrixYouCanPut")}
          </Text>
          <Progress
            value={progress * 100}
            aria-label={t("matrixCamera.matrixProcessingProgress")}
          />
          {error && (
            <ErrorBanner onRetry={() => setAttempt((value) => value + 1)}>
              {error}
            </ErrorBanner>
          )}
          <Button variant="default" size="compact-xs" onClick={onClose}>
            {t("common.cancel")}
          </Button>
        </Stack>
      )}
    </>
  );
}
