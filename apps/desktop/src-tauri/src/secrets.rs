//! The app's own vault (`app_core::os_vault`), under its product name: the
//! development apps have one of their own, beside the installed app's.
use app_core::os_vault::OsVault;
use tauri::AppHandle;

pub(crate) fn vault(app: &AppHandle) -> Result<OsVault, &'static str> {
    let service = app
        .config()
        .product_name
        .as_deref()
        .ok_or("The app has no product name.")?;
    // Only builds signed with the team profile carry the keychain group
    // (`icloud`): release builds and team-signed debug bundles. Development
    // builds keep school logins in the login keychain.
    #[cfg(all(target_os = "macos", icloud))]
    return Ok(OsVault::with_icloud_keychain(service));
    #[cfg(not(all(target_os = "macos", icloud)))]
    Ok(OsVault::local(service))
}
