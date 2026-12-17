// Every command this plugin exposes must be listed here; Tauri generates its permissions.
const COMMANDS: &[&str] = &[
    "ping",
    "status",
    "quick_scan",
    "full_scan",
    "last_scan",
    "plan_fix",
    "fix",
    "fix_all",
    "cache_info",
    "cache_clean",
    "reset_everything",
    "undo",
    "open_link",
];

fn main() {
    println!("cargo:rerun-if-changed=../../rules/conflicting_software.json");
    println!("cargo:rerun-if-changed=../../schemas/gta5_settings.json");
    println!("cargo:rerun-if-changed=test-manifest.xml");
    // Test binaries of this package link Tauri (wry) and need the Common Controls v6 manifest on Windows/MSVC.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        let manifest = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("test-manifest.xml");
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", manifest.display());
    }
    tauri_plugin::Builder::new(COMMANDS).build();
}
