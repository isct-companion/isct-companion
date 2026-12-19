//! Connects the image engine to the vision port used by scans.
use super::{MatrixAlphabetService, MatrixOcrError, MatrixTracker};
use crate::{
    picture::{
        MatrixAnalysis, MatrixAnalysisFrame, MatrixFullLuma, MatrixLuma, MatrixPicture,
        MatrixPlanes, MatrixPoint, MatrixYuvFrame,
    },
    readings::MatrixReading,
    vision::{MatrixCut, MatrixGridTrack, MatrixGridTracker, MatrixScanError, MatrixVision},
};
use std::sync::Arc;

fn scan_error(error: MatrixOcrError) -> MatrixScanError {
    match error {
        MatrixOcrError::GridNotFound | MatrixOcrError::InvalidImage(_) => {
            MatrixScanError::Unreadable(error.to_string())
        }
        MatrixOcrError::Cancelled => MatrixScanError::Ended,
        MatrixOcrError::Unavailable => MatrixScanError::Unavailable,
        other => MatrixScanError::Backend(other.to_string()),
    }
}
fn point([x, y]: [f64; 2]) -> MatrixPoint {
    MatrixPoint { x, y }
}

struct Tracker(MatrixTracker);
impl MatrixGridTracker for Tracker {
    fn track(
        &mut self,
        planes: MatrixPlanes<'_>,
        time_s: f64,
    ) -> Result<MatrixGridTrack, MatrixScanError> {
        let track = self
            .0
            .track(&MatrixAnalysisFrame {
                width: planes.width,
                height: planes.height,
                luma: planes.luma,
                chroma: planes.chroma,
                time: time_s,
            })
            .map_err(scan_error)?;
        Ok(MatrixGridTrack {
            display: track.display.map(|q| q.map(point)),
            body: track.body.map(|q| q.map(point)),
            keyframe: track.keyframe,
            elapsed_ms: track.elapsed_ms,
        })
    }
}

#[derive(Default)]
struct Vision {
    alphabet: MatrixAlphabetService,
}
impl MatrixVision for Vision {
    fn available(&self) -> bool {
        super::available()
    }
    fn warm_up(&self) -> Result<(), MatrixScanError> {
        // A blank cell still runs the model once, so the session is resident.
        self.alphabet
            .recognize(&[vec![255; 96 * 96]])
            .map(|_| ())
            .map_err(scan_error)
    }
    fn tracker(&self) -> Box<dyn MatrixGridTracker> {
        Box::new(Tracker(MatrixTracker::default()))
    }
    fn decode(&self, encoded: &[u8]) -> Result<MatrixPicture, MatrixScanError> {
        super::matrix_picture(encoded).map_err(scan_error)
    }
    fn analyse(&self, frame: &MatrixYuvFrame<'_>) -> Result<MatrixAnalysis, MatrixScanError> {
        super::matrix_analysis_from_yuv(frame).map_err(scan_error)
    }
    fn full_luma(&self, frame: &MatrixYuvFrame<'_>) -> Result<MatrixFullLuma, MatrixScanError> {
        super::matrix_full_luma_from_yuv(frame).map_err(scan_error)
    }
    fn cut(
        &self,
        luma: MatrixLuma<'_>,
        body: [MatrixPoint; 4],
    ) -> Result<MatrixCut, MatrixScanError> {
        let cut = super::capture_matrix_keyframe(
            luma.luma,
            luma.width,
            luma.height,
            body.map(|p| [p.x, p.y]),
        )
        .map_err(scan_error)?;
        Ok(MatrixCut {
            quads: cut.quads.into_iter().map(|q| q.map(point)).collect(),
            glyphs: cut.glyphs,
        })
    }
    fn recognize(&self, images: &[Vec<u8>]) -> Result<Vec<MatrixReading>, MatrixScanError> {
        self.alphabet.recognize(images).map_err(scan_error)
    }
}

/// The capability every shell hands to `MatrixCameraDriver::new`.
pub fn matrix_vision() -> Arc<dyn MatrixVision> {
    Arc::new(Vision::default())
}

#[cfg(all(test, not(matrix_ocr)))]
#[path = "../tests/engine__unavailable.rs"]
mod unavailable_tests;
