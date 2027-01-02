//! Reading a Matrix card, from a photo or the live camera. The
//! `MatrixCameraDriver` runs a camera session exactly as on desktop; a phone
//! hands it one YUV frame at a time and draws the state it returns.
#[cfg(not(feature = "ocr"))]
use crate::session::unavailable;
use crate::{operation::Operation, SdkError, Session};
#[cfg(feature = "ocr")]
use crate::{
    operation::{on_a_blocking_thread, OperationResult},
    types::ErrorCode,
    CoreEvent,
};
use std::sync::Arc;
#[cfg(feature = "ocr")]
use tool_matrix::{
    MatrixCameraDriver, MatrixCameraSnapshot, MatrixVote, MatrixYuvFrame, MatrixYuvMatrix,
};

/// One 4:2:0 camera frame. NV12 (iOS) passes its CbCr plane as `u` and the
/// same plane without its first byte as `v`, with `uv_pixel_stride` 2;
/// Android passes `YUV_420_888`'s planes with their own strides.
#[derive(Clone, Debug, uniffi::Record)]
pub struct MatrixCameraFrame {
    /// Increasing per session; the drawn outline names the frame it fits.
    pub frame_id: u32,
    pub width: u32,
    pub height: u32,
    pub y: Vec<u8>,
    pub y_row_stride: u32,
    pub u: Vec<u8>,
    pub v: Vec<u8>,
    pub uv_row_stride: u32,
    pub uv_pixel_stride: u32,
    /// BT.709 (HD video) rather than BT.601 coefficients.
    pub bt709: bool,
    pub full_range: bool,
    /// Capture time in milliseconds, increasing.
    pub captured_ms: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum MatrixCameraPhase {
    Capturing,
    Processing,
    Complete,
}

#[derive(Clone, Copy, Debug, uniffi::Record)]
pub struct MatrixPoint {
    pub x: f64,
    pub y: f64,
}

/// How a scanned cell is shown for review; the scan decides it, shells colour by it.
#[derive(Clone, Copy, Debug, uniffi::Enum)]
pub enum MatrixConfidence {
    High,
    Medium,
    Low,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct MatrixCell {
    pub text: String,
    /// Confirmed by enough independent observations.
    pub stable: bool,
    pub level: MatrixConfidence,
}
#[cfg(feature = "ocr")]
impl From<MatrixVote> for MatrixCell {
    fn from(vote: MatrixVote) -> Self {
        use tool_matrix::MatrixConfidence as C;
        Self {
            text: vote.text,
            stable: vote.stable,
            level: match vote.level {
                C::High => MatrixConfidence::High,
                C::Medium => MatrixConfidence::Medium,
                C::Low => MatrixConfidence::Low,
            },
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct MatrixCameraState {
    pub phase: MatrixCameraPhase,
    /// Card outline in the frame's normalized coordinates (A1 top-left,
    /// clockwise), empty when no card is in view.
    pub bounds: Vec<MatrixPoint>,
    pub bounds_frame_id: Option<u32>,
    pub ready_cells: u32,
    pub elapsed_ms: f64,
    pub timed_out: bool,
    /// Row order A1…J1, A2…; blank until a cell has evidence.
    pub cells: Vec<MatrixCell>,
}
#[cfg(feature = "ocr")]
impl From<MatrixCameraSnapshot> for MatrixCameraState {
    fn from(s: MatrixCameraSnapshot) -> Self {
        use tool_matrix::MatrixCameraPhase as P;
        Self {
            phase: match s.phase {
                P::Capturing => MatrixCameraPhase::Capturing,
                P::Processing => MatrixCameraPhase::Processing,
                P::Complete => MatrixCameraPhase::Complete,
            },
            bounds: s
                .bounds
                .map(|corners| {
                    corners
                        .iter()
                        .map(|point| MatrixPoint { x: point.x, y: point.y })
                        .collect()
                })
                .unwrap_or_default(),
            bounds_frame_id: s.bounds_frame_id,
            ready_cells: s.ready_cells as u32,
            elapsed_ms: s.capture_elapsed_ms,
            timed_out: s.timed_out,
            cells: s.cells.into_iter().map(MatrixCell::from).collect(),
        }
    }
}

/// A live scan runs on a blocking worker. Dropping the camera handle or
/// shutting down the session stops it even if no more frames arrive.
#[derive(uniffi::Object)]
pub struct MatrixCameraSession {
    #[cfg(feature = "ocr")]
    driver: Arc<MatrixCameraDriver>,
    #[cfg(feature = "ocr")]
    result: tokio::sync::watch::Receiver<Option<Result<MatrixCameraState, SdkError>>>,
    #[cfg_attr(not(feature = "ocr"), allow(dead_code))]
    id: String,
}

#[uniffi::export]
impl MatrixCameraSession {
    /// Tracks the frame and, when Core asks for it, reads its cells. Call
    /// from the camera queue, one frame at a time; drop frames meanwhile.
    pub fn submit(&self, frame: MatrixCameraFrame) -> Result<MatrixCameraState, SdkError> {
        #[cfg(feature = "ocr")]
        {
            let v = MatrixYuvFrame {
                width: frame.width,
                height: frame.height,
                y: &frame.y,
                y_row_stride: frame.y_row_stride,
                u: &frame.u,
                v: &frame.v,
                uv_row_stride: frame.uv_row_stride,
                uv_pixel_stride: frame.uv_pixel_stride,
                matrix: if frame.bt709 {
                    MatrixYuvMatrix::Bt709
                } else {
                    MatrixYuvMatrix::Bt601
                },
                full_range: frame.full_range,
            };
            self.driver
                .submit(&self.id, frame.frame_id, &v, frame.captured_ms)
                .map(Into::into)
                .map_err(SdkError::from)
        }
        #[cfg(not(feature = "ocr"))]
        {
            let _ = frame;
            Err(unavailable("OCR backend"))
        }
    }
    /// Resolves even if capture stalls, using the result of the OCR worker.
    pub async fn completion(&self) -> Result<MatrixCameraState, SdkError> {
        #[cfg(feature = "ocr")]
        {
            let mut result = self.result.clone();
            let ready = result
                .wait_for(Option::is_some)
                .await
                .map_err(|_| SdkError::closed())?;
            ready.clone().ok_or_else(SdkError::closed)?
        }
        #[cfg(not(feature = "ocr"))]
        Err(unavailable("OCR backend"))
    }
    pub fn stop(&self) {
        #[cfg(feature = "ocr")]
        self.driver.stop(&self.id);
    }
}

impl Drop for MatrixCameraSession {
    fn drop(&mut self) {
        #[cfg(feature = "ocr")]
        self.driver.stop(&self.id);
    }
}

#[uniffi::export]
impl Session {
    /// Starts a live scan; the ten-second budget starts now.
    pub fn begin_matrix_camera(&self) -> Result<Arc<MatrixCameraSession>, SdkError> {
        self.inner.check_open()?;
        #[cfg(feature = "ocr")]
        {
            let driver = self.inner.matrix.clone();
            let id = driver.begin()?;
            let (completed, result) = tokio::sync::watch::channel(None);
            let camera = Arc::new(MatrixCameraSession { driver, id: id.clone(), result });
            self.admit(
                move |inner| async move {
                    let driver = inner.matrix.clone();
                    let scan = id.clone();
                    let worker =
                        on_a_blocking_thread(move || Ok(driver.process(&scan, |_| true)?.into()));
                    tokio::pin!(worker);
                    tokio::select! {
                        result = &mut worker => result,
                        _ = inner.closed.cancelled() => {
                            inner.matrix.stop(&id);
                            worker.await
                        }
                    }
                },
                move |ended| {
                    completed.send_replace(Some(ended));
                },
            )?;
            Ok(camera)
        }
        #[cfg(not(feature = "ocr"))]
        Err(unavailable("OCR backend"))
    }

    /// Loads the model and warms it up, which the first scan would wait for.
    pub async fn prepare_scanner(&self) -> Result<(), SdkError> {
        #[cfg(feature = "ocr")]
        {
            self.run_blocking(|inner| Ok(inner.matrix.warm_up()?)).await
        }
        #[cfg(not(feature = "ocr"))]
        {
            self.inner.check_open()?;
            Err(unavailable("OCR backend"))
        }
    }

    pub fn scan_matrix(&self, image: Vec<u8>) -> Result<Arc<Operation>, SdkError> {
        #[cfg(feature = "ocr")]
        {
            self.start(true, move |inner, operation_id, cancel| {
                on_a_blocking_thread(move || {
                    if cancel.is_cancelled() {
                        return Err(SdkError::new(
                            ErrorCode::Cancelled,
                            "The operation was cancelled.",
                        ));
                    }
                    // The same driver as a camera frame: one detector, cut and model.
                    let scan = inner.matrix.scan_photo(&image, |completed, total| {
                        let _ = inner.events.publish(CoreEvent::OcrProgress {
                            operation_id,
                            completed: completed as u64,
                            total: total as u64,
                        });
                        !cancel.is_cancelled()
                    })?;
                    Ok(OperationResult::Recognitions {
                        cells: scan.cells.into_iter().map(Into::into).collect(),
                    })
                })
            })
        }
        #[cfg(not(feature = "ocr"))]
        {
            let _ = image;
            self.start(true, |_, _, _| async { Err(unavailable("OCR backend")) })
        }
    }
}

/// Whether this device can read a card.
pub(crate) fn ocr_available() -> bool {
    #[cfg(feature = "ocr")]
    {
        tool_matrix::available()
    }
    #[cfg(not(feature = "ocr"))]
    {
        false
    }
}
