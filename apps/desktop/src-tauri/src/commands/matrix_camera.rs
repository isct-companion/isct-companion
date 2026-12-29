//! Desktop camera transport. `MatrixCameraDriver` runs the session,
//! the tracker hand-off and the OCR consumer for every shell; this file only
//! moves bytes. The webview sends every new video frame as two raw 960 px
//! planes (luma, R-G) over binary IPC and, when Core asks, the
//! full-resolution luma of that same frame for the 70 cells.
use crate::CommandError;
use app_core::error::MatrixFailure;
use std::sync::Arc;
use tauri::State;
use tool_matrix::{
    MatrixCameraDriver, MatrixCameraSnapshot, MatrixLuma, MatrixPlanes, MatrixScanError,
};

/// The one Matrix driver of the app: camera sessions and photo scans.
#[derive(Clone)]
pub(crate) struct MatrixScan(pub(crate) Arc<MatrixCameraDriver>);
impl Default for MatrixScan {
    fn default() -> Self {
        let driver = MatrixCameraDriver::new(tool_matrix::matrix_vision());
        #[cfg(debug_assertions)]
        let driver = driver.with_inspector(log_frame_quality);
        Self(Arc::new(driver))
    }
}

pub(super) fn scan_failed(error: MatrixScanError) -> CommandError {
    MatrixFailure(error).into()
}

/// Header of a binary camera request; the body is the raw planes.
struct FrameHeader {
    session_id: String,
    frame_id: u32,
    width: u32,
    height: u32,
    captured_ms: f64,
}
fn frame_request<'a>(
    request: &'a tauri::ipc::Request<'_>,
    planes: usize,
) -> Result<(FrameHeader, &'a [u8]), MatrixScanError> {
    let header = |name: &str| {
        request
            .headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| MatrixScanError::InvalidFrame(format!("Missing {name}.")))
    };
    let number = |name: &str| -> Result<f64, MatrixScanError> {
        header(name)?
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v >= 0.)
            .ok_or_else(|| MatrixScanError::InvalidFrame(format!("Invalid {name}.")))
    };
    let parsed = FrameHeader {
        session_id: header("x-matrix-session")?.to_owned(),
        frame_id: number("x-matrix-frame")? as u32,
        width: number("x-matrix-width")? as u32,
        height: number("x-matrix-height")? as u32,
        captured_ms: number("x-matrix-captured")?,
    };
    let tauri::ipc::InvokeBody::Raw(body) = request.body() else {
        return Err(MatrixScanError::InvalidFrame("Expected raw planes.".into()));
    };
    let pixels = parsed.width as u64 * parsed.height as u64;
    if !(32..=8192).contains(&parsed.width)
        || !(32..=8192).contains(&parsed.height)
        || body.len() as u64 != pixels * planes as u64
    {
        return Err(MatrixScanError::InvalidFrame("Plane size mismatch.".into()));
    }
    Ok((parsed, body))
}
#[cfg(debug_assertions)]
fn log_frame_quality(cut: &tool_matrix::MatrixCut) {
    // Numeric measurements only: no photographs, glyph pixels or letters.
    let range = |measure: fn(&tool_matrix::MatrixCaptureGlyph) -> f64| {
        let mut values: Vec<_> = cut.glyphs.iter().map(measure).collect();
        values.sort_by(f64::total_cmp);
        (
            values.first().copied().unwrap_or_default(),
            values.get(values.len() / 2).copied().unwrap_or_default(),
            values.last().copied().unwrap_or_default(),
        )
    };
    log::info!(
        "[matrix-camera] keyframe source_px={:?} contrast={:?} sharpness={:?} centering={:?}",
        range(|g| g.source_size),
        range(|g| g.contrast),
        range(|g| g.sharpness),
        range(|g| g.centering),
    );
}
/// Explicit local opt-in for replay: `ISCT_MATRIX_RECORD_DIR` makes a debug
/// build save every analysed frame's raw planes (`.planes`: luma then R-G)
/// and every keyframe's full-resolution luma (`.full`), indexed with sizes and
/// webview capture times in `frames.jsonl`. These are card images: use a
/// disposable card and keep recordings local.
#[cfg(debug_assertions)]
fn record_frame(frame: &FrameHeader, kind: &str, bytes: &[u8]) {
    use std::io::Write;
    let Some(root) = std::env::var_os("ISCT_MATRIX_RECORD_DIR") else {
        return;
    };
    let save = || -> std::io::Result<()> {
        let directory = std::path::PathBuf::from(root).join(&frame.session_id);
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&directory)?;
        let file = format!("{:06}.{kind}", frame.frame_id);
        std::fs::write(directory.join(&file), bytes)?;
        let line = serde_json::json!({
            "file": file, "kind": kind, "frameId": frame.frame_id,
            "width": frame.width, "height": frame.height, "capturedMs": frame.captured_ms,
        });
        let mut index = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(directory.join("frames.jsonl"))?;
        writeln!(index, "{line}")
    };
    if let Err(error) = save() {
        log::error!("[matrix-camera] frame recording failed: {error}");
    }
}
#[tauri::command]
pub(crate) fn begin_matrix_camera(
    webview: tauri::Webview,
    scan: State<'_, MatrixScan>,
) -> Result<String, CommandError> {
    crate::require_local_main(&webview)?;
    scan.0.begin().map_err(scan_failed)
}
#[cfg(not(debug_assertions))]
#[tauri::command]
pub(crate) fn stop_matrix_camera(
    webview: tauri::Webview,
    scan: State<'_, MatrixScan>,
    session_id: String,
) -> Result<(), CommandError> {
    crate::require_local_main(&webview)?;
    scan.0.stop(&session_id);
    Ok(())
}
/// A debug build also writes the session's timings to `matrix-scan/latest.json`
/// in the app cache; the webview measures them only in such a build
/// (`ISCT_DEV_BUILD`).
#[cfg(debug_assertions)]
#[tauri::command]
pub(crate) fn stop_matrix_camera(
    webview: tauri::Webview,
    scan: State<'_, MatrixScan>,
    session_id: String,
    app: tauri::AppHandle,
    capture: Option<tool_matrix::MatrixCaptureMetrics>,
) -> Result<(), CommandError> {
    use tauri::Manager;
    crate::require_local_main(&webview)?;
    if let Some(diagnostics) = scan.0.stop(&session_id) {
        // Aggregate performance only; never serialize candidates or their letters.
        let save = || -> Result<(), Box<dyn std::error::Error>> {
            let directory = app.path().app_cache_dir()?.join("matrix-scan");
            std::fs::create_dir_all(&directory)?;
            let report = serde_json::json!({"sessionId":session_id,"version":app.config().version,"core":diagnostics,"capture":capture});
            app_core::process::durable_replace(
                &directory.join("latest.json"),
                &serde_json::to_vec_pretty(&report)?,
            )?;
            Ok(())
        };
        if let Err(error) = save() {
            log::error!("Matrix performance report unavailable: {error}");
        }
    }
    Ok(())
}
/// The fast loop: one frame's 960 px luma and R-G planes.
#[tauri::command]
pub(crate) async fn track_matrix_camera_frame(
    webview: tauri::Webview,
    scan: State<'_, MatrixScan>,
    request: tauri::ipc::Request<'_>,
) -> Result<MatrixCameraSnapshot, CommandError> {
    crate::require_local_main(&webview)?;
    let (frame, body) = frame_request(&request, 2).map_err(scan_failed)?;
    let body = body.to_vec();
    let driver = scan.0.clone();
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(debug_assertions)]
        if driver.poll(&frame.session_id)?.phase == tool_matrix::MatrixCameraPhase::Capturing {
            record_frame(&frame, "planes", &body);
        }
        let (luma, chroma) = body.split_at(body.len() / 2);
        driver.track(
            &frame.session_id,
            frame.frame_id,
            MatrixPlanes {
                width: frame.width,
                height: frame.height,
                luma,
                chroma,
            },
            frame.captured_ms,
        )
    })
    .await
    .map_err(CommandError::join)?
    .map_err(scan_failed)
}
/// A requested keyframe: the full-resolution luma of the frame named in the
/// last snapshot's `keyframeFrameId`.
#[tauri::command]
pub(crate) async fn capture_matrix_keyframe(
    webview: tauri::Webview,
    scan: State<'_, MatrixScan>,
    request: tauri::ipc::Request<'_>,
) -> Result<MatrixCameraSnapshot, CommandError> {
    crate::require_local_main(&webview)?;
    let (frame, body) = frame_request(&request, 1).map_err(scan_failed)?;
    let body = body.to_vec();
    let driver = scan.0.clone();
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(debug_assertions)]
        record_frame(&frame, "full", &body);
        driver.keyframe(
            &frame.session_id,
            frame.frame_id,
            MatrixLuma {
                width: frame.width,
                height: frame.height,
                luma: &body,
            },
        )
    })
    .await
    .map_err(CommandError::join)?
    .map_err(scan_failed)
}
#[tauri::command]
pub(crate) async fn process_matrix_camera(
    webview: tauri::Webview,
    scan: State<'_, MatrixScan>,
    session_id: String,
    on_progress: tauri::ipc::Channel<MatrixCameraSnapshot>,
) -> Result<MatrixCameraSnapshot, CommandError> {
    crate::require_local_main(&webview)?;
    let driver = scan.0.clone();
    tauri::async_runtime::spawn_blocking(move || {
        driver.process(&session_id, |snapshot| on_progress.send(snapshot.clone()).is_ok())
    })
    .await
    .map_err(CommandError::join)?
    .map_err(scan_failed)
}
