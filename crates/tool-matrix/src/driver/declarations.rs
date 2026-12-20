use crate::{
    capture::{MatrixCameraPhase, MatrixCameraSnapshot, MatrixCaptureMetrics, MatrixFrameTimeline},
    picture::MatrixPoint,
    readings::{MatrixConfidence, MatrixReading, MatrixVote},
    vision::MatrixScanOutline,
};

pub fn declarations(cfg: &ts_rs::Config) -> Vec<String> {
    use ts_rs::TS;
    vec![
        MatrixPoint::decl(cfg),
        MatrixReading::decl(cfg),
        MatrixVote::decl(cfg),
        MatrixConfidence::decl(cfg),
        MatrixScanOutline::decl(cfg),
        MatrixCaptureMetrics::decl(cfg),
        MatrixFrameTimeline::decl(cfg),
        MatrixCameraPhase::decl(cfg),
        MatrixCameraSnapshot::decl(cfg),
    ]
}
