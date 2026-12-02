//! The page and centred image rectangle used for both preview and PDF output.

pub struct ImageLayout {
    pub page_width: i32,
    pub page_height: i32,
    /// Equal insets at opposite edges, in PDF points.
    pub inset_x: f64,
    pub inset_y: f64,
}

pub fn layout(
    paper_size: (i32, i32),
    margin_hundredths_mm: i32,
    width: f64,
    height: f64,
    quarter_turns: u8,
    flip_paper: bool,
) -> Option<ImageLayout> {
    if !(width.is_finite() && width > 0.0 && height.is_finite() && height > 0.0) {
        return None;
    }
    let (paper_width, paper_height) = paper_size;
    let sideways = quarter_turns % 2 == 1;
    // Turning the picture turns the paper too, including for a square photo.
    let landscape = (width > height) ^ sideways ^ flip_paper;
    let (w, h) = if landscape {
        (paper_height, paper_width)
    } else {
        (paper_width, paper_height)
    };
    let points = |hundredths_mm: i32| f64::from(hundredths_mm) * 72.0 / 2540.0;
    let page_width = points(w).round() as i32;
    let page_height = points(h).round() as i32;
    let (w, h) = (f64::from(page_width), f64::from(page_height));
    let (width, height) = if sideways {
        (height, width)
    } else {
        (width, height)
    };
    let margin = points(margin_hundredths_mm);
    let scale = ((w - 2.0 * margin) / width).min((h - 2.0 * margin) / height);
    Some(ImageLayout {
        page_width,
        page_height,
        inset_x: (w - width * scale) / 2.0,
        inset_y: (h - height * scale) / 2.0,
    })
}
