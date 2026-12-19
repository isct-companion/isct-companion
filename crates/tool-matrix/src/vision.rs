//! The vision port describes the work a scan asks of an image backend, independent of session state.
//!
//! Desktop, iOS and Android reach a backend only through `MatrixCameraDriver`,
//! so a still photo and a camera frame are read by the same detector, the same
//! cell cut and the same model.
use crate::{
    picture::*,
    readings::{MatrixReading, CELLS},
};
use serde::Serialize;
use thiserror::Error;

#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub(crate) struct MatrixScanOutline {
    pub bounds: [MatrixPoint; 4],
}

#[derive(Debug, Error, Serialize)]
#[serde(tag = "kind", content = "detail", rename_all = "camelCase")]
pub enum MatrixScanError {
    #[error("This camera scan has ended. Open the camera again.")]
    Ended,
    #[error("Invalid matrix frame: {0}")]
    InvalidFrame(String),
    /// A still photo without a readable Matrix, or not an image at all.
    #[error("{0}")]
    Unreadable(String),
    /// This build or device has no OCR backend; shells hide the scanner.
    #[error("Matrix scanner is unavailable in this build.")]
    Unavailable,
    #[error("{0}")]
    Backend(String),
}
pub(crate) fn outline(quads: &[[MatrixPoint; 4]]) -> Result<MatrixScanOutline, MatrixScanError> {
    if quads.len() != CELLS
        || quads.iter().flatten().any(|p| {
            !p.x.is_finite()
                || !p.y.is_finite()
                || !(0. ..=1.).contains(&p.x)
                || !(0. ..=1.).contains(&p.y)
        })
    {
        return Err(MatrixScanError::InvalidFrame(
            "Expected 70 normalized cell quadrilaterals.".into(),
        ));
    }
    Ok(MatrixScanOutline {
        bounds: [quads[0][0], quads[9][1], quads[69][2], quads[60][3]],
    })
}
/// The tracker's verdict on one frame, in normalized frame coordinates.
pub struct MatrixGridTrack {
    /// Smoothed body corners, for drawing only.
    pub display: Option<[MatrixPoint; 4]>,
    /// Body corners as measured on this frame (A1 top-left, clockwise).
    pub body: Option<[MatrixPoint; 4]>,
    /// The fit on this frame is good enough to cut cells from.
    pub keyframe: bool,
    pub elapsed_ms: f64,
}
/// Whether the cells of a tracked frame may be cut for recognition: a fresh
/// fit whose whole body lies inside the frame. A grid reaching past the edge
/// is still drawn, but its cut-off cells would only feed the model fragments.
/// Live sessions and dataset exports decide keyframes here.
pub fn keyframe_ready(track: &MatrixGridTrack) -> bool {
    track.keyframe
        && track.body.is_some_and(|body| {
            body.iter()
                .all(|p| (0. ..=1.).contains(&p.x) && (0. ..=1.).contains(&p.y))
        })
}
/// The 70 cells cut from one picture with the grid fitted on it.
pub struct MatrixCut {
    pub quads: Vec<[MatrixPoint; 4]>,
    pub glyphs: Vec<MatrixCaptureGlyph>,
}
/// Grid state of one camera session; frames arrive in capture order.
pub trait MatrixGridTracker: Send {
    fn track(
        &mut self,
        planes: MatrixPlanes<'_>,
        time_s: f64,
    ) -> Result<MatrixGridTrack, MatrixScanError>;
}
pub trait MatrixVision: Send + Sync {
    /// Compile-time availability of the model backend.
    fn available(&self) -> bool;
    fn warm_up(&self) -> Result<(), MatrixScanError>;
    fn tracker(&self) -> Box<dyn MatrixGridTracker>;
    /// An encoded photo (PNG, JPEG, WebP), oriented and alpha-composited.
    fn decode(&self, encoded: &[u8]) -> Result<MatrixPicture, MatrixScanError>;
    /// The analysis planes of a native camera frame, on every frame.
    fn analyse(&self, frame: &MatrixYuvFrame<'_>) -> Result<MatrixAnalysis, MatrixScanError>;
    /// The full-resolution luma of a native camera frame, only for the
    /// keyframes the driver asks for.
    fn full_luma(&self, frame: &MatrixYuvFrame<'_>) -> Result<MatrixFullLuma, MatrixScanError>;
    fn cut(
        &self,
        luma: MatrixLuma<'_>,
        body: [MatrixPoint; 4],
    ) -> Result<MatrixCut, MatrixScanError>;
    /// At most ten 96×96 grayscale cells per call.
    fn recognize(&self, images: &[Vec<u8>]) -> Result<Vec<MatrixReading>, MatrixScanError>;
}
