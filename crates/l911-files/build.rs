// Every command this plugin exposes must be listed here; Tauri generates its permissions.
const COMMANDS: &[&str] = &[
    "ping",
    "overview",
    "tree",
    "status",
    "read",
    "validate",
    "write",
    "visual_get",
    "visual_set",
    "visual_create",
    "visual_schema",
    "backups",
    "diff",
    "restore",
    "baseline_create",
    "baseline_dismiss",
    "rpf_list",
    "rpf_extract",
    "rpf_read_text",
    "watch_events",
    "rescan",
];

fn main() {
    // Test executables of this crate link Tauri, which imports `TaskDialogIndirect` from
    // comctl32 v6; without a manifest asking for v6 they fail to start
    // (STATUS_ENTRYPOINT_NOT_FOUND). Only this package's own executables (tests) get the
    // argument; crates that depend on l911-files are not affected.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
        );
    }
    tauri_plugin::Builder::new(COMMANDS).build();
}
