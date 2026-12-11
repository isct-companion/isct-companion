use super::{typescript, OUTPUT};

/// The desktop compiles against the checked-in file, not this rendering: a
/// Rust type or value changed without `yarn core:types` would still type-check
/// while Core sends JSON of another shape.
#[test]
fn the_checked_in_typescript_is_current() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(OUTPUT);
    let checked_in = std::fs::read_to_string(&path).unwrap();
    assert!(
        typescript().unwrap() == checked_in,
        "{OUTPUT} is stale: run `yarn core:types` and commit it"
    );
}
