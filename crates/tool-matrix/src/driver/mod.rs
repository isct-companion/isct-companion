//! The driver owns camera and photo sessions and recognition threads without implementing vision.
//!
//! Every shell feeds it frames (desktop: analysis planes, then a requested
//! keyframe; phones: one YUV frame) or an encoded photo, and renders the
//! snapshots it returns. The hand-off between tracker and capture schedule, the
//! pending keyframe and the OCR consumer live here only.
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]
use crate::{
    capture::{
        read_matrix_photo, MatrixCameraBatch, MatrixCameraDiagnostics, MatrixCameraPhase,
        MatrixCameraScanner, MatrixCameraSnapshot, MatrixCaptureFrame, MatrixTrackedFrame,
        CAPTURE_LIMIT,
    },
    picture::{MatrixLuma, MatrixPlanes, MatrixPoint, MatrixYuvFrame},
    readings::{MatrixReading, MatrixVote, CELLS},
    vision::{keyframe_ready, MatrixCut, MatrixGridTracker, MatrixScanError, MatrixVision},
};
use std::time::{Duration, Instant};

#[cfg(feature = "ts")]
mod declarations;
#[cfg(feature = "ts")]
pub use declarations::declarations;
use std::sync::{Arc, Condvar, Mutex};

type Inspector = Box<dyn Fn(&MatrixCut) + Send + Sync>;
type Clock = Arc<dyn Fn() -> Instant + Send + Sync>;

/// Image-side state of the live session: its tracker and the keyframe the capture schedule
/// requested (frame id and the grid fitted on that frame).
#[derive(Default)]
struct Geometry {
    session: String,
    tracker: Option<Box<dyn MatrixGridTracker>>,
    keyframe: Option<(u32, [MatrixPoint; 4])>,
}

/// A photo's readings in row order (A1…J1, A2…) and where the grid was found.
pub struct MatrixPhotoScan {
    pub cells: Vec<MatrixVote>,
    pub bounds: [MatrixPoint; 4],
}

/// Session state the consumer waits on and recognition threads report to.
/// A reading lands here whenever its thread returns, so the session's outcome
/// never waits for a recognizer that may not return.
#[derive(Default)]
struct Consumer {
    scanner: MatrixCameraScanner,
    /// A recognition failure for the named session, raised by its consumer.
    failure: Option<(String, MatrixScanError)>,
}
#[derive(Default)]
struct Shared {
    consumer: Mutex<Consumer>,
    changed: Condvar,
}

pub struct MatrixCameraDriver {
    vision: Arc<dyn MatrixVision>,
    shared: Arc<Shared>,
    geometry: Mutex<Geometry>,
    inspector: Option<Inspector>,
    clock: Clock,
    limit: Duration,
}
fn unavailable() -> MatrixScanError {
    MatrixScanError::Backend("Camera scanner state unavailable. Restart the app.".into())
}
impl MatrixCameraDriver {
    pub fn new(vision: Arc<dyn MatrixVision>) -> Self {
        Self {
            vision,
            shared: Arc::default(),
            geometry: Mutex::default(),
            inspector: None,
            clock: Arc::new(Instant::now),
            limit: CAPTURE_LIMIT,
        }
    }
    /// Replay runs the same session on a recording's timeline instead of the
    /// wall clock; every deadline, sample interval and trace reads this clock.
    pub fn with_clock(mut self, clock: impl Fn() -> Instant + Send + Sync + 'static) -> Self {
        self.clock = Arc::new(clock);
        self
    }
    /// A shorter budget lets tests reach the deadline on the wall clock.
    #[cfg(test)]
    pub(crate) fn with_limit(mut self, limit: Duration) -> Self {
        self.limit = limit;
        self
    }
    /// Debug tooling sees every cut keyframe (numeric measurements only).
    pub fn with_inspector(
        mut self,
        inspector: impl Fn(&MatrixCut) + Send + Sync + 'static,
    ) -> Self {
        self.inspector = Some(Box::new(inspector));
        self
    }
    pub fn available(&self) -> bool {
        self.vision.available()
    }
    pub fn warm_up(&self) -> Result<(), MatrixScanError> {
        self.vision.warm_up()
    }
    fn with<T>(&self, f: impl FnOnce(&mut MatrixCameraScanner) -> T) -> Result<T, MatrixScanError> {
        let result = self
            .shared
            .consumer
            .lock()
            .map(|mut consumer| f(&mut consumer.scanner))
            .map_err(|_| unavailable());
        self.shared.changed.notify_all();
        result
    }
    fn geometry<T>(&self, f: impl FnOnce(&mut Geometry) -> T) -> Result<T, MatrixScanError> {
        self.geometry
            .lock()
            .map(|mut geometry| f(&mut geometry))
            .map_err(|_| unavailable())
    }

    /// Starts a session; its ten-second budget starts now.
    pub fn begin(&self) -> Result<String, MatrixScanError> {
        if !self.vision.available() {
            return Err(MatrixScanError::Backend(
                "Matrix scanner is unavailable in this build.".into(),
            ));
        }
        let now = (self.clock)();
        let limit = self.limit;
        let id = self
            .shared
            .consumer
            .lock()
            .map(|mut consumer| {
                consumer.failure = None;
                consumer.scanner.begin_at(now, limit)
            })
            .map_err(|_| unavailable())?;
        self.shared.changed.notify_all();
        let tracker = self.vision.tracker();
        self.geometry(|g| {
            *g = Geometry {
                session: id.clone(),
                tracker: Some(tracker),
                keyframe: None,
            }
        })?;
        Ok(id)
    }
    /// Ends the session and returns its aggregate diagnostics, if it existed.
    pub fn stop(&self, id: &str) -> Option<MatrixCameraDiagnostics> {
        let diagnostics = self
            .with(|s| {
                let report = s.diagnostics(id, (self.clock)()).ok();
                s.stop(id);
                report
            })
            .ok()
            .flatten();
        let _ = self.geometry(|g| {
            if g.session == id {
                *g = Geometry::default();
            }
        });
        diagnostics
    }
    /// A lifecycle wakeup: the deadline advances even when video stalls.
    pub fn poll(&self, id: &str) -> Result<MatrixCameraSnapshot, MatrixScanError> {
        self.with(|s| s.observe(id, None, (self.clock)()))?
    }

    /// The fast loop: one frame's analysis planes. The snapshot carries the
    /// outline fitted on this very frame and, when the capture schedule wants its cells,
    /// `keyframe_frame_id == Some(frame_id)`.
    pub fn track(
        &self,
        id: &str,
        frame_id: u32,
        planes: MatrixPlanes<'_>,
        captured_ms: f64,
    ) -> Result<MatrixCameraSnapshot, MatrixScanError> {
        let current = self.poll(id)?;
        if current.phase != MatrixCameraPhase::Capturing {
            return Ok(current);
        }
        let track = self.geometry(|g| {
            if g.session != id {
                return Err(MatrixScanError::Ended);
            }
            g.tracker
                .as_mut()
                .ok_or(MatrixScanError::Ended)?
                .track(planes, captured_ms / 1000.)
        })??;
        let snapshot = self.with(|s| {
            s.track(
                id,
                MatrixTrackedFrame {
                    frame_id,
                    bounds: track.display,
                    keyframe_ready: keyframe_ready(&track),
                    analysis_ms: track.elapsed_ms,
                },
                (self.clock)(),
            )
        })??;
        let wanted = snapshot.keyframe_frame_id == Some(frame_id);
        self.geometry(|g| {
            if g.session == id {
                g.keyframe = track.body.filter(|_| wanted).map(|body| (frame_id, body));
            }
        })?;
        Ok(snapshot)
    }
    /// The requested keyframe: the full-resolution luma of the frame named in
    /// the last snapshot's `keyframe_frame_id`, cut with the grid fitted on it.
    /// A keyframe superseded by a newer request is dropped, not cut.
    pub fn keyframe(
        &self,
        id: &str,
        frame_id: u32,
        luma: MatrixLuma<'_>,
    ) -> Result<MatrixCameraSnapshot, MatrixScanError> {
        // A late reply for an older frame leaves a newer request pending.
        let grid = self.geometry(|g| match g.keyframe {
            Some((pending, body)) if g.session == id && pending == frame_id => {
                g.keyframe = None;
                Some(body)
            }
            _ => None,
        })?;
        let Some(body) = grid else {
            return self.poll(id);
        };
        let cut = self.vision.cut(luma, body)?;
        if let Some(inspect) = &self.inspector {
            inspect(&cut);
        }
        let frame = MatrixCaptureFrame {
            frame_id,
            quads: cut.quads,
            glyphs: cut.glyphs,
        };
        self.with(|s| s.observe(id, Some(frame), (self.clock)()))?
    }
    /// A native camera frame: tracked and, when Core asks for it, cut at once
    /// from the full resolution this call already holds. Only that keyframe
    /// pays for the full-resolution luma; every other frame converts just
    /// its analysis planes.
    pub fn submit(
        &self,
        id: &str,
        frame_id: u32,
        frame: &MatrixYuvFrame<'_>,
        captured_ms: f64,
    ) -> Result<MatrixCameraSnapshot, MatrixScanError> {
        let current = self.poll(id)?;
        if current.phase != MatrixCameraPhase::Capturing {
            return Ok(current);
        }
        let analysis = self.vision.analyse(frame)?;
        let snapshot = self.track(id, frame_id, analysis.planes(), captured_ms)?;
        if snapshot.keyframe_frame_id == Some(frame_id) {
            let full = self.vision.full_luma(frame)?;
            return self.keyframe(id, frame_id, full.view());
        }
        Ok(snapshot)
    }

    /// The consumer: reserves microbatches, hands each to a recognition
    /// thread and reports progress until the session completes, stops or
    /// fails. Core settles the outcome itself: whichever comes first, the
    /// readings or the deadline, ends the session, and a reading that returns
    /// after that is dropped. A blocked recognizer therefore never holds the
    /// session open. `progress` returning false ends it.
    pub fn process(
        &self,
        id: &str,
        mut progress: impl FnMut(&MatrixCameraSnapshot) -> bool,
    ) -> Result<MatrixCameraSnapshot, MatrixScanError> {
        let mut reported = 0;
        let result = (|| loop {
            let mut consumer = self.shared.consumer.lock().map_err(|_| unavailable())?;
            if consumer
                .failure
                .as_ref()
                .is_some_and(|(owner, _)| owner == id)
            {
                if let Some((_, failure)) = consumer.failure.take() {
                    return Err(failure);
                }
            }
            let current = consumer.scanner.observe(id, None, (self.clock)())?;
            if current.phase == MatrixCameraPhase::Complete {
                return Ok(current);
            }
            if let Some(batch) = consumer.scanner.batch(id, (self.clock)())? {
                drop(consumer);
                self.dispatch(id, batch)?;
                continue;
            }
            if current.completed_samples != reported {
                drop(consumer);
                reported = current.completed_samples;
                if !progress(&current) {
                    return Err(MatrixScanError::Ended);
                }
                continue;
            }
            // Wait under the same lock as the reservation so a frame, a
            // reading or a stop arriving in between cannot be missed; the
            // wait never outlasts the deadline.
            let wait = consumer.scanner.idle_wait(id, (self.clock)())?;
            if !wait.is_zero() {
                let _ = self
                    .shared
                    .changed
                    .wait_timeout(consumer, wait)
                    .map_err(|_| unavailable())?;
            }
        })();
        if result.is_err() {
            self.with(|s| s.stop(id))?;
        }
        result
    }

    /// Reads one reserved batch on its own thread and applies the readings
    /// when it returns. A session that ended meanwhile keeps its outcome:
    /// `apply` leaves a finished session frozen and a stopped one is gone.
    fn dispatch(&self, id: &str, batch: MatrixCameraBatch) -> Result<(), MatrixScanError> {
        let (vision, shared, clock, id) = (
            self.vision.clone(),
            self.shared.clone(),
            self.clock.clone(),
            id.to_owned(),
        );
        std::thread::Builder::new()
            .name("matrix-recognize".into())
            .spawn(move || {
                let readings = vision.recognize(&batch.images);
                let Ok(mut consumer) = shared.consumer.lock() else {
                    return;
                };
                let applied =
                    readings.and_then(|r| consumer.scanner.apply(&id, &batch, r, clock()));
                if let Err(error) = applied {
                    if consumer.scanner.is_active(&id) && !matches!(error, MatrixScanError::Ended) {
                        consumer.failure = Some((id, error));
                    }
                }
                drop(consumer);
                shared.changed.notify_all();
            })
            .map(|_| ())
            .map_err(|e| MatrixScanError::Backend(format!("Matrix recognition thread: {e}")))
    }

    /// One consumer step is reserve, recognize, apply; `process` loops over
    /// them, and replay calls them itself to place the model's latency on the
    /// recording's timeline.
    pub fn reserve(&self, id: &str) -> Result<Option<MatrixCameraBatch>, MatrixScanError> {
        self.with(|s| s.batch(id, (self.clock)()))?
    }
    pub fn recognize(
        &self,
        batch: &MatrixCameraBatch,
    ) -> Result<Vec<MatrixReading>, MatrixScanError> {
        self.vision.recognize(&batch.images)
    }
    pub fn apply(
        &self,
        id: &str,
        batch: &MatrixCameraBatch,
        readings: Vec<MatrixReading>,
    ) -> Result<MatrixCameraSnapshot, MatrixScanError> {
        self.with(|s| s.apply(id, batch, readings, (self.clock)()))?
    }

    /// A still photo, read as one frame of a live session: a fresh tracker
    /// finds the grid, the same cut and admission apply, and each admitted
    /// cell gets one reading through the same evidence vote.
    pub fn scan_photo(
        &self,
        encoded: &[u8],
        mut progress: impl FnMut(usize, usize) -> bool,
    ) -> Result<MatrixPhotoScan, MatrixScanError> {
        // Shells show progress at once, before the picture is decoded.
        if !progress(0, CELLS) {
            return Err(MatrixScanError::Ended);
        }
        let picture = self.vision.decode(encoded)?;
        let track = self.vision.tracker().track(picture.planes(), 0.)?;
        let body = track.body.ok_or_else(|| {
            MatrixScanError::Unreadable(
                "Could not locate all 7 × 10 cells. Include the A–J header and 1–7 row labels in a focused photo."
                    .into(),
            )
        })?;
        let cut = self.vision.cut(picture.full(), body)?;
        let cells = read_matrix_photo(cut, |images| self.vision.recognize(images), progress)?;
        Ok(MatrixPhotoScan {
            cells,
            bounds: body,
        })
    }
}
#[cfg(test)]
#[path = "../tests/matrix_scan__driver.rs"]
mod tests;

#[cfg(all(test, matrix_ocr))]
#[path = "../tests/driver__vision.rs"]
mod vision_tests;
