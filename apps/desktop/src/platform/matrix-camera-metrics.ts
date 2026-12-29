import type {
  MatrixCameraSnapshot,
  MatrixCaptureMetrics,
  MatrixFrameTimeline,
} from "@app/generated/persistence";

/** Frames kept in the capture timeline of one session (about 20 s at 30 fps). */
const TIMELINE_LIMIT = 600;

/** One camera session's timings, pairing each frame's capture, IPC reply and
 * paint (see matrix_track_report). Development builds only: the native side
 * writes them to matrix-scan/latest.json. */
export function matrixCameraMetrics() {
  let captureStarted: number | undefined;
  let firstOutlineAt: number | undefined;
  const capture: MatrixCaptureMetrics = {
    elapsedMs: 0,
    trackedMs: null,
    frames: 0,
    frameMs: [],
    timeline: [],
  };
  return {
    capture,
    started() {
      captureStarted = performance.now();
    },
    outlined() {
      firstOutlineAt ??= performance.now();
    },
    replied(
      frame: Pick<
        MatrixFrameTimeline,
        "frameId" | "mediaMs" | "capturedMs" | "sentMs"
      >,
      snapshot: MatrixCameraSnapshot,
      frameStarted: number,
    ) {
      const respondedMs = performance.now();
      if (capture.timeline.length < TIMELINE_LIMIT)
        capture.timeline.push({
          ...frame,
          respondedMs,
          sequence: snapshot.sequence,
          boundsFrameId: snapshot.boundsFrameId,
          paintedMs: null,
          paintedMediaMs: null,
          liveMediaMs: null,
        });
      capture.frames += 1;
      capture.frameMs.push(respondedMs - frameStarted);
      if (capture.frameMs.length > 128) capture.frameMs.shift();
    },
    painted(frameId: number, liveMediaMs: number) {
      const entry = capture.timeline.at(-1);
      if (entry?.frameId !== frameId) return;
      entry.paintedMs = performance.now();
      entry.paintedMediaMs = entry.mediaMs;
      entry.liveMediaMs = liveMediaMs;
    },
    released() {
      const now = performance.now();
      if (captureStarted !== undefined)
        capture.elapsedMs = now - captureStarted;
      if (firstOutlineAt !== undefined)
        capture.trackedMs = now - firstOutlineAt;
    },
  };
}
