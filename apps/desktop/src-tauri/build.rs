use std::{
    collections::BTreeMap,
    env,
    error::Error,
    fmt::Write,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

/// The desktop tools, in page order, and the Rust targets each is built for: the
/// one place a tool's platforms are named. Each tool is a Tauri plugin of the
/// same name (`src/plugins/`); the code tests the tool, not the system
/// (`#[cfg(tool = "campus-printer")]`), and the page lists what the binary
/// reports (`__ISCT_COMPANION_TOOLS__`).
const TOOLS: &[(&str, &[&str])] = &[
    (
        "campus-wifi",
        &[
            "aarch64-apple-darwin",
            "x86_64-apple-darwin",
            "x86_64-pc-windows-msvc",
        ],
    ),
    (
        "campus-vpn",
        &[
            "aarch64-apple-darwin",
            "x86_64-apple-darwin",
            "x86_64-pc-windows-msvc",
        ],
    ),
    (
        "campus-printer",
        &[
            "aarch64-apple-darwin",
            "x86_64-apple-darwin",
            "x86_64-pc-windows-msvc",
        ],
    ),
];

/// Commands that each tool grants to the main window.
fn plugin(tool: &str) -> tauri_build::InlinedPlugin {
    use tauri_build::{DefaultPermissionRule, InlinedPlugin};
    let commands: &[&str] = match tool {
        "campus-printer" => &["status", "install"],
        "campus-vpn" => &[
            "status",
            "connect",
            "disconnect",
            "on_demand",
            "publishers",
            "install",
        ],
        "campus-wifi" => &["status", "connect"],
        _ => panic!("{tool} has no plugin"),
    };
    InlinedPlugin::new()
        .commands(commands)
        .default_permission(DefaultPermissionRule::AllowAllCommands)
}

fn build_macos_bridge() {
    let sources = [
        "../../apple-widgets/macOS/WidgetBridge.swift",
        "../../apple-shared/NetworkPath.swift",
        "src/system_events/SystemEvents.swift",
    ];
    for source in sources {
        println!("cargo::rerun-if-changed={source}");
    }
    let out = out_dir();
    let arch = env::var("CARGO_CFG_TARGET_ARCH").expect("Target architecture is missing");
    let arch = match arch.as_str() {
        "aarch64" => "arm64",
        "x86_64" => "x86_64",
        _ => unreachable!("Unsupported Mac architecture: {arch}"),
    };
    let target = format!("{arch}-apple-macos15.0");
    let status = Command::new("xcrun")
        .args([
            "--sdk",
            "macosx",
            "swiftc",
            "-target",
            &target,
            "-O",
            "-parse-as-library",
            "-emit-library",
            "-static",
            "-o",
        ])
        .arg(out.join("libisct_macos_bridge.a"))
        .args(sources)
        .status()
        .expect("Could not start the Swift compiler");
    assert!(status.success(), "Could not compile the macOS bridge");
    println!("cargo::rustc-link-search=native={}", out.display());
    println!("cargo::rustc-link-lib=static=isct_macos_bridge");
    println!("cargo::rustc-link-lib=framework=WidgetKit");
    println!("cargo::rustc-link-lib=framework=Network");
    // The bridge loads the Swift runtime as @rpath/libswiftCore.dylib; macOS
    // keeps it in /usr/lib/swift, which no rpath of the binary names otherwise.
    println!("cargo::rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
}

/// The shared UI catalog of one language.
struct Catalog {
    language: &'static str,
    words: BTreeMap<String, String>,
}

impl Catalog {
    fn read(language: &'static str) -> Result<Self, Box<dyn Error>> {
        let mut words = BTreeMap::new();
        for suffix in [".json", ".common.json"] {
            let path = format!("../../../resources/locales/{language}{suffix}");
            println!("cargo::rerun-if-changed={path}");
            words.extend(serde_json::from_slice::<BTreeMap<String, String>>(&fs::read(path)?)?);
        }
        Ok(Self { language, words })
    }

    fn word(&self, key: &str) -> Result<&str, String> {
        let word = self.words.get(key);
        word.map(String::as_str)
            .ok_or_else(|| format!("{}: missing {key}", self.language))
    }

    /// A struct's fields, each with the word of its key.
    fn write_fields(
        &self,
        source: &mut String,
        fields: &[(&str, &str)],
    ) -> Result<(), Box<dyn Error>> {
        for (field, key) in fields {
            writeln!(source, "        {field}: {:?},", self.word(key)?)?;
        }
        Ok(())
    }

    /// `name: &[(key, word), ..],` with the words of the keys `wanted`.
    fn write_table(
        &self,
        source: &mut String,
        name: &str,
        wanted: impl Fn(&str) -> bool,
    ) -> Result<(), Box<dyn Error>> {
        writeln!(source, "    {name}: &[")?;
        for (key, word) in self.words.iter().filter(|(key, _)| wanted(key)) {
            writeln!(source, "        ({key:?}, {word:?}),")?;
        }
        writeln!(source, "    ],")?;
        Ok(())
    }
}

const WINDOW_TEXT: [(&str, &str); 5] = [
    ("title", "window.close.prompt.title"),
    ("message", "window.close.prompt.message"),
    ("quit", "common.quit"),
    ("cancel", "common.cancel"),
    ("remember", "window.close.prompt.remember"),
];

const SIGN_IN_TEXT: [(&str, &str); 6] = [
    ("title", "schoolWeb.signIn.title"),
    ("retry", "schoolWeb.signIn.retry"),
    ("user", "schoolWeb.signIn.user"),
    ("password", "schoolWeb.signIn.password"),
    ("sign_in", "schoolWeb.signIn.button"),
    ("cancel", "common.cancel"),
];

// Native controls and the Windows print queue use the shared UI catalogs
// without a running WebView.
fn write_native_text(os: &str) -> Result<(), Box<dyn Error>> {
    let mut source = String::new();
    for (language, name) in [("en", "EN"), ("ja", "JA"), ("zh", "ZH")] {
        let catalog = Catalog::read(language)?;
        writeln!(source, "static {name}: NativeText = NativeText {{")?;
        match os {
            "macos" => write_macos_text(&mut source, &catalog)?,
            "windows" => write_windows_text(&mut source, &catalog)?,
            _ => return Ok(()),
        }
        writeln!(source, "}};")?;
    }
    fs::write(out_dir().join("native_text.rs"), source)?;
    Ok(())
}

fn write_macos_text(source: &mut String, catalog: &Catalog) -> Result<(), Box<dyn Error>> {
    writeln!(source, "    window: WindowText {{")?;
    catalog.write_fields(source, &WINDOW_TEXT)?;
    let in_dock = [
        ("keep", "window.close.keepInDock"),
        ("background", "window.background.dock"),
    ];
    catalog.write_fields(source, &in_dock)?;
    writeln!(source, "    }},")?;
    let reason = catalog.word("settings.secrets.promptAction")?;
    writeln!(source, "    verify_owner: {reason:?},")?;
    writeln!(source, "    sign_in: SignInText {{")?;
    catalog.write_fields(source, &SIGN_IN_TEXT)?;
    // The school sites' names, which Core names by key
    // (`app_core::school::school_site_name_key`).
    catalog.write_table(source, "sites", |key| {
        key.starts_with("web.site.")
            || key == "webRouter.tokyoTechPortal"
            || key == "common.syllabus"
    })?;
    writeln!(source, "    }},")?;
    Ok(())
}

fn write_windows_text(source: &mut String, catalog: &Catalog) -> Result<(), Box<dyn Error>> {
    writeln!(source, "    window: WindowText {{")?;
    catalog.write_fields(source, &WINDOW_TEXT)?;
    let in_tray = [
        ("keep", "window.close.minimizeToTray"),
        ("tray_show", "tray.show"),
        ("background", "window.background.tray"),
    ];
    catalog.write_fields(source, &in_tray)?;
    writeln!(source, "    }},")?;
    let reason = catalog.word("settings.secrets.promptTitle")?;
    writeln!(source, "    verify_owner: {reason:?},")?;
    // Core supplies the print result keys at runtime.
    catalog.write_table(source, "campus_print", |key| {
        key.starts_with("campusPrint.") || key.starts_with("tools.campusPrinter.")
    })?;
    writeln!(source, "    leave_page: {:?},", catalog.word("web.leaveThisPage")?)?;
    Ok(())
}

fn out_dir() -> PathBuf {
    PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR is missing"))
}

/// The identifier `scripts/desktop/tauri.mjs` gives development builds.
const DEV_IDENTIFIER: &str = "app.isctcompanion.dev";
/// The identifier it gives the demo build (`yarn desktop:demo`).
const DEMO_IDENTIFIER: &str = "app.isctcompanion.demo";

fn main() {
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if os == "macos" {
        build_macos_bridge();
    }
    if let Err(error) = write_native_text(&os) {
        panic!("Generating native desktop text failed: {error}");
    }
    let demo_build = env::var_os("CARGO_FEATURE_DEMO").is_some();
    let tools = declare_tools(demo_build);
    let isolated = declare_isolated_dev(demo_build);
    declare_icloud(&os, isolated);
    // Windows reads the Matrix card with LiteRT. tool-matrix's build fetched the
    // pinned DLL; stage it where tauri.windows.conf.json bundles it beside
    // the executable (before tauri_build checks that the resource exists).
    if os == "windows" {
        if let Some(dll) = env::var_os("DEP_LITERT_DLL") {
            let staged = Path::new("vendor/litert");
            fs::create_dir_all(staged).expect("Creating vendor/litert failed");
            fs::copy(dll, staged.join("libLiteRt.dll")).expect("Staging libLiteRt.dll failed");
        }
    }
    let attributes =
        tauri_build::Attributes::new().plugins(tools.iter().map(|tool| (*tool, plugin(tool))));
    if let Err(error) = tauri_build::try_build(attributes) {
        panic!("{error:#}");
    }
}

/// Tells the code which tools this binary has (`cfg(tool = ..)`).
fn declare_tools(demo_build: bool) -> Vec<&'static str> {
    let target = env::var("TARGET").expect("Rust target is missing");
    let ids = TOOLS
        .iter()
        .map(|(id, _)| format!("\"{id}\""))
        .collect::<Vec<_>>();
    println!("cargo::rustc-check-cfg=cfg(tool, values({}))", ids.join(", "));
    // The demo app has no campus tools: on launch the VPN plugin would watch
    // the helper the release app installed, and the scene shows no tools.
    let tools = TOOLS
        .iter()
        .filter(|(_, targets)| !demo_build && targets.contains(&target.as_str()))
        .map(|(id, _)| *id)
        .collect::<Vec<_>>();
    for tool in &tools {
        println!("cargo::rustc-cfg=tool=\"{tool}\"");
    }
    println!("cargo::rustc-env=ISCT_DESKTOP_TOOLS={}", tools.join(","));
    tools
}

/// `scripts/desktop/tauri.mjs` gives development builds (`tauri dev`, and a
/// debug bundle without the team profile) their own identifier and
/// productName, so their data folder, single-instance lock and credential
/// service are not the release app's. The Tauri CLI hands that override to
/// the build as TAURI_CONFIG; code that would touch the release app's state
/// is compiled out with `isolated_dev`.
fn declare_isolated_dev(demo_build: bool) -> bool {
    println!("cargo::rustc-check-cfg=cfg(isolated_dev)");
    println!("cargo::rerun-if-env-changed=TAURI_CONFIG");
    let identifier = env::var("TAURI_CONFIG").ok().map(|config| {
        let config: serde_json::Value =
            serde_json::from_str(&config).expect("TAURI_CONFIG is not JSON");
        config["identifier"].as_str().unwrap_or_default().to_owned()
    });
    // The demo scene and the demo identifier come only together, so the
    // fictional workspace can never land in the release or dev app's data.
    assert_eq!(
        demo_build,
        identifier.as_deref() == Some(DEMO_IDENTIFIER),
        "the `demo` feature builds only as {DEMO_IDENTIFIER} (`yarn desktop:demo`)"
    );
    let isolated = identifier
        .as_deref()
        .is_some_and(|identifier| [DEV_IDENTIFIER, DEMO_IDENTIFIER].contains(&identifier));
    if isolated {
        println!("cargo::rustc-cfg=isolated_dev");
    }
    isolated
}

/// CloudKit traps (SIGILL) instead of returning an error in a binary that
/// lacks the iCloud container entitlement. Unsigned macOS debug builds lack
/// it; `scripts/desktop/tauri.mjs` sets ISCT_APPLE_ENTITLED when it signs the
/// bundle with the entitlements and a provisioning profile that grants them.
/// Development builds never get it: their identifier is not the profile's.
fn declare_icloud(os: &str, isolated: bool) {
    println!("cargo::rustc-check-cfg=cfg(icloud)");
    println!("cargo::rerun-if-env-changed=ISCT_APPLE_ENTITLED");
    let apple = env::var("CARGO_CFG_TARGET_VENDOR").is_ok_and(|vendor| vendor == "apple");
    let debug = env::var_os("CARGO_CFG_DEBUG_ASSERTIONS").is_some();
    let entitled = env::var("ISCT_APPLE_ENTITLED").is_ok_and(|value| value == "1");
    if apple && !isolated && (os != "macos" || !debug || entitled) {
        println!("cargo::rustc-cfg=icloud");
    }
}
