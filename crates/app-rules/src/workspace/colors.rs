use crate::workspace::contracts::Course;

// The palette is a design token shared with every shell (design/tokens/course.json).
include!("course_palette.rs");

const IMPORT_DEFAULTS: [&str; 2] = ["#526e91", "#556b8d"];

impl Course {
    /// The colour the course shows in: the person's, its own, or one of the
    /// palette by its code.
    pub(crate) fn display_color(&self) -> String {
        let chosen = self.overrides.as_ref();
        let chosen = chosen.and_then(|overrides| overrides.color.as_deref());
        if let Some(color) = chosen.filter(|color| !color.is_empty()) {
            return color.into();
        }
        let own = self.color.as_str();
        if !own.is_empty() && !IMPORT_DEFAULTS.contains(&own.to_ascii_lowercase().as_str()) {
            return own.into();
        }
        let code = self.code.split(['-', '[']).next().unwrap_or_default();
        let key = if code.is_empty() { &self.meta.id } else { code };
        palette_color(key).into()
    }
}

/// A weekly personal event's colour: the one the person chose, else a
/// palette colour picked by its title, so one meeting keeps its colour in
/// every quarter it is copied to.
pub fn event_color(chosen: Option<&str>, title: &str) -> String {
    chosen
        .filter(|color| is_hex_color(color))
        .map(str::to_owned)
        .unwrap_or_else(|| palette_color(title.trim()).into())
}

pub fn is_hex_color(value: &str) -> bool {
    value.len() == 7
        && value.starts_with('#')
        && value[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn palette_color(key: &str) -> &'static str {
    let hash = key.chars().fold(2_166_136_261_u32, |value, character| {
        let mut units = [0_u16; 2];
        let code_unit = character.encode_utf16(&mut units)[0];
        (value ^ u32::from(code_unit)).wrapping_mul(16_777_619)
    });
    COURSE_PALETTE[hash as usize % COURSE_PALETTE.len()]
}
