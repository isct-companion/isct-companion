//! The tests over files kept outside the repository (LMS pages saved from a
//! real account, the published room table) compile only when those are given
//! (`capture-gate`).
fn main() {
    capture_gate::dir("moodle_ws_captures", "MOODLE_WS_CAPTURES");
    capture_gate::file("rooms_export", "ISCT_ROOMS_EXPORT");
}
