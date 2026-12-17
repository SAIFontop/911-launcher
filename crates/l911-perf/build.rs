// Every command this plugin exposes must be listed here; Tauri generates its permissions.
const COMMANDS: &[&str] = &[
    "ping",
    "live_start",
    "live_stop",
    "live_state",
    "benchmark_start",
    "benchmark_result",
    "benchmarks",
    "tweaks",
    "tweak_apply",
    "tweak_revert",
    "revert_all",
    "autotune_start",
    "autotune_next",
    "autotune_cancel",
    "autotune_state",
    "overlay_toggle",
    "gpu_info",
    "vram_estimate",
];

fn main() {
    println!("cargo:rerun-if-changed=test-manifest.xml");
    // Test binaries of this package link Tauri (wry) and need the Common Controls v6 manifest on
    // Windows/MSVC (otherwise they die with STATUS_ENTRYPOINT_NOT_FOUND). Only affects this package's
    // own test/example binaries, never the app.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        let manifest = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("test-manifest.xml");
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", manifest.display());
    }
    tauri_plugin::Builder::new(COMMANDS).build();
}
