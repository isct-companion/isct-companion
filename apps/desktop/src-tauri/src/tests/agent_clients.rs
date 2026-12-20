use super::*;

fn connection(token: &str) -> ConnectionInfo {
    ConnectionInfo {
        url: "http://127.0.0.1:47832/mcp".into(),
        token: token.into(),
    }
}

// The files belong to other programs and to the person: an install adds its
// entry, a second one with a new token replaces it, a removal takes it out
// again, and nothing else in the file moves.
#[test]
fn codex_keeps_everything_else_in_its_configuration() {
    let theirs = "# mine\nmodel = \"o5\"\n\n[mcp_servers.docs]\ncommand = \"docs\" # local\n\n[tui]\nnotifications = true\n";
    let installed = config::codex_with(theirs, Some(&connection("old"))).unwrap();
    assert!(config::codex_has(&installed, &connection("old")));
    for line in theirs.lines() {
        assert!(installed.contains(line), "{line}\n{installed}");
    }
    let approved = installed.replace(
        &format!("[mcp_servers.{SERVER}]\n"),
        &format!("[mcp_servers.{SERVER}]\ntool_timeout_sec = 90\n"),
    );
    assert_ne!(approved, installed);
    assert!(!config::codex_has(&approved, &connection("new")));
    let renewed = config::codex_with(&approved, Some(&connection("new"))).unwrap();
    assert!(config::codex_has(&renewed, &connection("new")));
    assert!(renewed.contains("tool_timeout_sec = 90"), "{renewed}");
    assert_eq!(config::codex_with(&installed, None).unwrap(), theirs);

    let first = config::codex_with("", Some(&connection("new"))).unwrap();
    assert!(config::codex_has(&first, &connection("new")));
    assert!(config::codex_with("model = ", Some(&connection("new"))).is_err());
}

#[test]
fn json_clients_keep_their_other_servers_and_order() {
    let theirs = r#"{"zeta": {"b": 1, "a": [1,  2]}, "mcpServers": {"git": {"command": "gk"}}}"#;
    let installed = config::json_with(theirs, Some(&connection("old"))).unwrap();
    assert!(config::json_has(&installed, &connection("old")));
    assert!(!config::json_has(&installed, &connection("new")));
    assert!(config::json_names_it(&installed));
    assert!(installed.find("zeta") < installed.find("mcpServers"));
    assert!(
        installed.contains(r#"{"b": 1, "a": [1,  2]}"#),
        "{installed}"
    );
    let removed = config::json_with(&installed, None).unwrap();
    let values = |text: &str| serde_json::from_str::<serde_json::Value>(text).unwrap();
    assert_eq!(values(&removed), values(theirs));

    let first = config::json_with("", Some(&connection("new"))).unwrap();
    assert!(config::json_has(&first, &connection("new")));
    // A file with comments or a mistake is the person's to mend.
    assert!(config::json_with("{ // note\n}", Some(&connection("new"))).is_err());
}

// Dotfiles are often links into a repository: the link stays, and a file that
// cannot be read is left as it was.
#[cfg(unix)]
#[test]
fn an_edit_goes_through_a_link_and_leaves_a_broken_file_alone() {
    let folder = std::env::temp_dir().join(format!("isct-clients-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&folder).unwrap();
    let (real, link) = (folder.join("dotfiles.json"), folder.join("mcp.json"));
    std::fs::write(&real, "{}").unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();
    edit(&link, |text| {
        config::json_with(text, Some(&connection("new")))
    })
    .unwrap();
    assert!(link.is_symlink());
    assert!(config::json_has(&read(&real).unwrap(), &connection("new")));
    std::fs::write(&real, "{ broken").unwrap();
    edit(&link, |text| {
        config::json_with(text, Some(&connection("new")))
    })
    .unwrap_err();
    assert_eq!(read(&real).unwrap(), "{ broken");
    std::fs::remove_dir_all(folder).unwrap();
}

// The manifest and the proxy it starts are two files that must agree: the
// entry point is in the archive, and the proxy reads every variable it is
// given.
#[test]
fn the_claude_extension_starts_its_proxy_and_is_found_once_installed() {
    let packed = bundle::pack(
        "IsctCompanion",
        "http://127.0.0.1:47832/mcp",
        Path::new("/data/agent-token"),
    )
    .unwrap();
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(packed)).unwrap();
    let manifest: serde_json::Value =
        serde_json::from_reader(archive.by_name("manifest.json").unwrap()).unwrap();
    let entry = manifest["server"]["entry_point"].as_str().unwrap();
    let proxy = std::io::read_to_string(archive.by_name(entry).unwrap()).unwrap();
    for variable in manifest["server"]["mcp_config"]["env"]
        .as_object()
        .unwrap()
        .keys()
    {
        assert!(proxy.contains(variable.as_str()), "{variable}");
    }
    // As Claude unpacks it, among others and with other files about.
    let folder = std::env::temp_dir().join(format!("isct-extensions-{}", uuid::Uuid::new_v4()));
    assert!(!bundle::is_among(&folder));
    std::fs::create_dir_all(folder.join("other")).unwrap();
    std::fs::write(folder.join("other/manifest.json"), r#"{"name":"figma"}"#).unwrap();
    assert!(!bundle::is_among(&folder));
    let own = folder.join(format!("local.mcpb.isctcompanion.{SERVER}"));
    std::fs::create_dir_all(&own).unwrap();
    std::fs::write(own.join("manifest.json"), manifest.to_string()).unwrap();
    assert!(bundle::is_among(&folder));
    std::fs::remove_dir_all(folder).unwrap();
}
