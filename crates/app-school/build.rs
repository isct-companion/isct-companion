//! Enable school protocol tests only for captures supplied by the developer.
fn main() {
    use capture_gate::dir;

    dir("kyomu_captures", "KYOMU_CAPTURES");
    dir("lms_module_captures", "LMS_MODULE_CAPTURES");
    dir("vpn_captures", "VPN_CAPTURES");
    dir("moodle_ws_captures", "MOODLE_WS_CAPTURES");
    dir("moodle_envelope_captures", "MOODLE_ENVELOPE_CAPTURES");
}
