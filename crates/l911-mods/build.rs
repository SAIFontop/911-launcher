// Every command this plugin exposes must be listed here; Tauri generates its permissions.
const COMMANDS: &[&str] = &["ping", "status", "list", "files", "active", "import", "plan", "install", "discard", "uninstall", "toggle", "set_load_order", "conflicts", "conflict_pick", "health", "compat", "profiles", "profile_save", "profile_delete", "profile_activate", "profile_bind", "weapons", "weapon_apply", "weapon_preview", "graphics_schema", "graphics_doc", "graphics_apply", "preset_apply", "settings_get", "settings_set"];

fn main() {
    // Test executables link Tauri, which imports `TaskDialogIndirect` from comctl32 v6; without a
    // manifest asking for v6 they fail to start (STATUS_ENTRYPOINT_NOT_FOUND). Same as l911-files.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
        );
    }
    tauri_plugin::Builder::new(COMMANDS).build();
}
