//! `yarn core:types`: writes Core's TypeScript view for the desktop frontend.

use app_core::ts_export::{typescript, OUTPUT};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(OUTPUT);
    std::fs::write(path, typescript()?)?;
    Ok(())
}
