//! Enable the ingest test over student pages only for captures supplied by the
//! developer.
fn main() {
    capture_gate::dir("kyomu_captures", "KYOMU_CAPTURES");
}
