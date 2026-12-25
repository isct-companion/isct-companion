use crate::{readings::CELLS, MatrixPoint, MatrixYuvFrame, MatrixYuvMatrix};

pub(crate) fn frame<'a>(w: u32, h: u32, y: &'a [u8], uv: &'a [u8]) -> MatrixYuvFrame<'a> {
    MatrixYuvFrame {
        width: w,
        height: h,
        y,
        y_row_stride: w,
        u: uv,
        v: &uv[1..],
        uv_row_stride: w,
        uv_pixel_stride: 2,
        matrix: MatrixYuvMatrix::Bt601,
        full_range: true,
    }
}

pub(crate) fn alphabet(cell: usize) -> char {
    (b'A' + (cell % 26) as u8) as char
}

pub(crate) fn grid() -> Vec<[MatrixPoint; 4]> {
    (0..CELLS)
        .map(|i| {
            let x = (i % 10) as f64 / 10.;
            let y = (i / 10) as f64 / 7.;
            [
                MatrixPoint { x, y },
                MatrixPoint { x: x + 0.09, y },
                MatrixPoint {
                    x: x + 0.09,
                    y: y + 0.13,
                },
                MatrixPoint { x, y: y + 0.13 },
            ]
        })
        .collect()
}
