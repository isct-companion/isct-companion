//! The image engine implements the vision port over its compile-time backend, independent of capture scheduling.
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::todo,
        clippy::unimplemented,
        clippy::unreachable
    )
)]

use crate::picture::MatrixCaptureGlyph;
#[cfg(not(matrix_ocr))]
use crate::{
    picture::{MatrixAnalysis, MatrixAnalysisFrame, MatrixFullLuma, MatrixPicture, MatrixYuvFrame},
    readings::MatrixReading,
};
use serde::Serialize;
use thiserror::Error;

#[cfg(matrix_ocr)]
mod backend;
mod vision;
pub use vision::matrix_vision;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum MatrixTrackMode {
    /// No grid on this frame.
    Lost,
    /// Found from scratch and fitted.
    Detected,
    /// Refitted to the printed lines from the tracked prediction.
    Refitted,
    /// Followed from the previous frame by optical flow.
    Tracked,
}
/// The geometry of one analysed frame, in that frame's normalized coordinates.
pub struct MatrixTrack {
    pub mode: MatrixTrackMode,
    /// Body corners (A1 top-left, clockwise) as measured, for cropping.
    pub body: Option<[[f64; 2]; 4]>,
    /// Smoothed body corners, for drawing only.
    pub display: Option<[[f64; 2]; 4]>,
    /// The grid was fitted on this frame with a low residual: cells may be
    /// cut from the full-resolution version of exactly this frame.
    pub keyframe: bool,
    /// Reprojection residual of this frame's fit, in cells.
    pub residual: Option<f64>,
    /// Gate that rejected this frame's fit, if one ran and failed.
    pub reason: Option<&'static str>,
    /// Body corners of each stage that ran (seed, fit, track), for replay.
    pub stages: Vec<(&'static str, [[f64; 2]; 4])>,
    pub elapsed_ms: f64,
}

pub struct MatrixKeyframe {
    pub quads: Vec<[[f64; 2]; 4]>,
    pub glyphs: Vec<MatrixCaptureGlyph>,
}

/// Compile-time backend availability; model initialization remains lazy.
pub const fn available() -> bool {
    cfg!(matrix_ocr)
}

/// Largest encoded image `scan` accepts.
pub(crate) const MAX_IMAGE_BYTES: usize = 20 * 1024 * 1024;

/// Reject an oversized image before a shell transport-decodes it: `len` is the
/// byte length of a base64 text payload carrying the encoded image.
pub fn check_base64_image_len(len: usize) -> Result<(), MatrixOcrError> {
    if len > MAX_IMAGE_BYTES.div_ceil(3) * 4 {
        Err(image_too_large())
    } else {
        Ok(())
    }
}

pub(crate) fn image_too_large() -> MatrixOcrError {
    MatrixOcrError::InvalidImage("Choose a valid image smaller than 20 MB.".into())
}

/// Photo recognition progress the desktop shell forwards: settled cells out of 70.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrProgress {
    pub completed: usize,
    pub total: usize,
}

#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum MatrixOcrError {
    #[error("Matrix scanner is busy. Try again after the current scan.")]
    Busy,
    #[error("{0}")]
    InvalidImage(String),
    #[error(
        "Could not locate all 7 × 10 cells. Include the A–J header and 1–7 row labels in a focused photo."
    )]
    GridNotFound,
    #[error("{0}")]
    Model(String),
    #[error("Matrix scan cancelled.")]
    Cancelled,
    #[error("Matrix scanner is unavailable in this build.")]
    Unavailable,
}

#[cfg(matrix_ocr)]
pub use backend::{
    capture_matrix_frame, capture_matrix_keyframe, matrix_analysis_from_yuv, matrix_analysis_image,
    matrix_full_luma_from_yuv, matrix_picture, MatrixAlphabetService, MatrixTracker,
};
#[cfg(all(matrix_ocr, feature = "training-tools"))]
pub use backend::{prepare_matrix_alphabet_input, MatrixAlphabetInput};

#[cfg(not(matrix_ocr))]
pub fn capture_matrix_keyframe(
    _luma: &[u8],
    _width: u32,
    _height: u32,
    _body: [[f64; 2]; 4],
) -> Result<MatrixKeyframe, MatrixOcrError> {
    Err(MatrixOcrError::Unavailable)
}
#[cfg(not(matrix_ocr))]
pub fn matrix_picture(_bytes: &[u8]) -> Result<MatrixPicture, MatrixOcrError> {
    Err(MatrixOcrError::Unavailable)
}
#[cfg(not(matrix_ocr))]
pub fn matrix_analysis_from_yuv(
    _frame: &MatrixYuvFrame<'_>,
) -> Result<MatrixAnalysis, MatrixOcrError> {
    Err(MatrixOcrError::Unavailable)
}
#[cfg(not(matrix_ocr))]
pub fn matrix_full_luma_from_yuv(
    _frame: &MatrixYuvFrame<'_>,
) -> Result<MatrixFullLuma, MatrixOcrError> {
    Err(MatrixOcrError::Unavailable)
}
#[cfg(not(matrix_ocr))]
#[derive(Default)]
pub struct MatrixTracker(());
#[cfg(not(matrix_ocr))]
impl MatrixTracker {
    pub fn track(
        &mut self,
        _frame: &MatrixAnalysisFrame<'_>,
    ) -> Result<MatrixTrack, MatrixOcrError> {
        Err(MatrixOcrError::Unavailable)
    }
}
// The stubs keep a private field like the real types, so callers build both
// with `default()`; a unit struct would invite `Type` literals that only
// compile where `matrix_ocr` is off.
#[cfg(not(matrix_ocr))]
#[derive(Clone, Default)]
pub struct MatrixAlphabetService(());
#[cfg(not(matrix_ocr))]
impl MatrixAlphabetService {
    pub fn recognize(&self, _images: &[Vec<u8>]) -> Result<Vec<MatrixReading>, MatrixOcrError> {
        Err(MatrixOcrError::Unavailable)
    }
}

#[cfg(test)]
#[path = "../tests/engine__limits.rs"]
mod limit_tests;
