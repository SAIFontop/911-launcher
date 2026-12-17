//! Every command the UI can call must also be in build.rs (so Tauri generates its permission) and in the
//! default permission set; otherwise the real app rejects it with "not allowed. Command not found" while
//! every mock-backed test still passes.

use std::collections::BTreeSet;

fn read(rel: &str) -> String {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(rel)).expect(rel)
}

fn block<'a>(text: &'a str, start: &str, end: &str) -> &'a str {
    let from = text.find(start).unwrap_or_else(|| panic!("{start} not found")) + start.len();
    let len = text[from..].find(end).unwrap_or_else(|| panic!("{end} not found"));
    &text[from..from + len]
}

fn idents(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '-'))
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

#[test]
fn every_registered_command_is_permitted() {
    let registered = idents(block(&read("src/lib.rs"), "collect_commands![", "]"));
    let built = idents(block(&read("build.rs"), "COMMANDS: &[&str] = &[", "];"));
    let allowed: BTreeSet<String> = idents(block(&read("permissions/default.toml"), "permissions = [", "]"))
        .into_iter()
        .filter_map(|p| p.strip_prefix("allow-").map(|c| c.replace('-', "_")))
        .collect();
    assert!(!registered.is_empty());
    assert_eq!(registered, built, "build.rs COMMANDS differ from collect_commands!");
    assert_eq!(registered, allowed, "permissions/default.toml differs from collect_commands!");
}
