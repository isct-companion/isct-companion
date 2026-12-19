//! Matrix points and pixel buffers shared across scans, with no image processing.
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct MatrixPoint {
    pub x: f64,
    pub y: f64,
}
/// Two row-major planes of one byte per pixel: Rec.601 luma and
/// `clamp(R - G + 128, 0, 255)`, the input of the grid tracker.
#[derive(Clone, Copy)]
pub struct MatrixPlanes<'a> {
    pub width: u32,
    pub height: u32,
    pub luma: &'a [u8],
    pub chroma: &'a [u8],
}
/// A full-resolution Rec.601 luma plane the 70 cells are cut from.
#[derive(Clone, Copy)]
pub struct MatrixLuma<'a> {
    pub width: u32,
    pub height: u32,
    pub luma: &'a [u8],
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatrixYuvMatrix {
    Bt601,
    Bt709,
}
/// One native camera frame in 4:2:0 YUV. `u`/`v` may alias one interleaved
/// plane (NV12/NV21): pass the plane twice, the second offset by one byte,
/// with `uv_pixel_stride` 2.
pub struct MatrixYuvFrame<'a> {
    pub width: u32,
    pub height: u32,
    pub y: &'a [u8],
    pub y_row_stride: u32,
    pub u: &'a [u8],
    pub v: &'a [u8],
    pub uv_row_stride: u32,
    pub uv_pixel_stride: u32,
    pub matrix: MatrixYuvMatrix,
    pub full_range: bool,
}
/// Owned analysis planes of one picture, the grid tracker's input.
pub struct MatrixAnalysis {
    pub width: u32,
    pub height: u32,
    pub luma: Vec<u8>,
    pub chroma: Vec<u8>,
}
impl MatrixAnalysis {
    pub fn planes(&self) -> MatrixPlanes<'_> {
        MatrixPlanes {
            width: self.width,
            height: self.height,
            luma: &self.luma,
            chroma: &self.chroma,
        }
    }
}
/// Owned full-resolution luma of one picture, the plane cells are cut from.
pub struct MatrixFullLuma {
    pub width: u32,
    pub height: u32,
    pub luma: Vec<u8>,
}
impl MatrixFullLuma {
    pub fn view(&self) -> MatrixLuma<'_> {
        MatrixLuma {
            width: self.width,
            height: self.height,
            luma: &self.luma,
        }
    }
}
/// One picture in the two sizes the pipeline reads: the analysis planes for
/// the grid tracker and the full-resolution luma for the cell cut.
pub struct MatrixPicture {
    pub analysis: MatrixAnalysis,
    pub full: MatrixFullLuma,
}
impl MatrixPicture {
    pub fn planes(&self) -> MatrixPlanes<'_> {
        self.analysis.planes()
    }
    pub fn full(&self) -> MatrixLuma<'_> {
        self.full.view()
    }
}
impl MatrixAnalysis {
    pub fn frame(&self, time: f64) -> MatrixAnalysisFrame<'_> {
        MatrixAnalysisFrame {
            width: self.width,
            height: self.height,
            luma: &self.luma,
            chroma: &self.chroma,
            time,
        }
    }
}

/// One camera frame for the geometry loop: two row-major planes of one byte
/// per pixel, Rec.601 luma and `clamp(R - G + 128, 0, 255)`. The R-G plane
/// carries the pink/white row boundaries, which luma alone does not place
/// reliably. `time` is the capture time in seconds, increasing.
pub struct MatrixAnalysisFrame<'a> {
    pub width: u32,
    pub height: u32,
    pub luma: &'a [u8],
    pub chroma: &'a [u8],
    pub time: f64,
}
/// Image capabilities report measurements; the capture schedule decides admission and retention.
pub struct MatrixCaptureGlyph {
    pub gray: Vec<u8>,
    pub contrast: f64,
    pub sharpness: f64,
    pub source_size: f64,
    pub centering: f64,
    pub glare: f64,
    /// Edge acuity: after a 5-95 % contrast stretch of the 48 px interior,
    /// the median over 4×4 blocks of each block's strongest gradient. Motion
    /// and defocus both widen the strokes' edges and lower it; exposure and
    /// print contrast do not.
    pub acuity: f64,
}
