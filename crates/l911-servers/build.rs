// Every command this plugin exposes must be listed here; Tauri generates its permissions.
const COMMANDS: &[&str] = &[
    "ping",
    "list",
    "facets",
    "get",
    "summaries",
    "live",
    "players",
    "resources",
    "history",
    "changes",
    "favorites",
    "favorite_add",
    "favorite_remove",
    "favorite_reorder",
    "favorite_set_profile",
    "queue_start",
    "queue_cancel",
    "queue_status",
    "join",
    "join_target",
    "compare",
    "refresh_all",
    "status",
    "connection",
    "connections",
    "latency",
];

fn main() {
    // Types for the master list come from proto/master.proto (verified, docs/findings/servers.md §1).
    // protox compiles the .proto in pure Rust, so no `protoc` is needed on the build machine.
    println!("cargo:rerun-if-changed=proto/master.proto");
    let fds = protox::compile(["proto/master.proto"], ["proto"]).expect("compile proto/master.proto");
    prost_build::Config::new()
        .compile_fds(fds)
        .expect("generate master.proto types");

    // This package's own test binaries link Tauri, which imports `TaskDialogIndirect` from comctl32 v6. Without the
    // Common-Controls v6 manifest Windows refuses to start them (STATUS_ENTRYPOINT_NOT_FOUND).
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' \
             version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
        );
    }

    tauri_plugin::Builder::new(COMMANDS).build();
}
