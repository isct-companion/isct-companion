//! The tests over the published room table compile only when its file is
//! given (`capture-gate`).
fn main() {
    capture_gate::file("rooms_export", "ISCT_ROOMS_EXPORT");
}
