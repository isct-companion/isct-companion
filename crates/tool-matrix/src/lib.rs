//! Reads Matrix cards from camera frames and photos without shell or Core dependencies.

// Lowest first: a module uses only those above it.
mod readings;
pub use readings::{MatrixConfidence, MatrixReading, MatrixVote};

mod picture;
pub use picture::{
    MatrixAnalysis, MatrixAnalysisFrame, MatrixCaptureGlyph, MatrixFullLuma, MatrixLuma,
    MatrixPicture, MatrixPlanes, MatrixPoint, MatrixYuvFrame, MatrixYuvMatrix,
};

mod vision;
pub use vision::{
    keyframe_ready, MatrixCut, MatrixGridTrack, MatrixGridTracker, MatrixScanError, MatrixVision,
};

mod capture;
pub use capture::{
    matrix_cell_admissible, matrix_frame_sharp, MatrixCameraBatch, MatrixCameraDiagnostics,
    MatrixCameraPhase, MatrixCameraScanner, MatrixCameraSnapshot, MatrixCaptureFrame,
    MatrixCaptureMetrics,
};

mod engine;
pub use engine::{
    available, capture_matrix_keyframe, check_base64_image_len, matrix_analysis_from_yuv,
    matrix_full_luma_from_yuv, matrix_picture, matrix_vision, MatrixAlphabetService,
    MatrixKeyframe, MatrixOcrError, MatrixTrack, MatrixTrackMode, MatrixTracker, OcrProgress,
};
#[cfg(matrix_ocr)]
pub use engine::{capture_matrix_frame, matrix_analysis_image};
#[cfg(all(matrix_ocr, feature = "training-tools"))]
pub use engine::{prepare_matrix_alphabet_input, MatrixAlphabetInput};

mod driver;
#[cfg(feature = "ts")]
pub use driver::declarations;
pub use driver::{MatrixCameraDriver, MatrixPhotoScan};

#[cfg(test)]
#[path = "tests/support.rs"]
mod test_support;
