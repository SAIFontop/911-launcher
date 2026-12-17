# Requests from the files session (wave 2)

Everything here touches files outside `crates/l911-files/`, `sidecars/gtaformats/`,
`ui/src/features/files/` and `schemas/`. Ordered by what blocks shipping first.

## 1. Decision: CodeWalker licence (user) — ship blocker
The official CodeWalker repo has no licence that allows redistribution ("released for educational
purposes only", `docs/findings/files.md` §5). Shipping `gtaformats.exe` needs dexyfex's permission or a
different library. Development and tests are unaffected. Until decided, keep the sidecar out of release
bundles (everything except the RPF browser and "create visualsettings.dat" works without it; those show
"gtaformats is not installed" — `files.sidecar_missing`).

## 2. `src-tauri/tauri.conf.json` — bundle the sidecar (when §1 is cleared)
```jsonc
"bundle": {
  "externalBin": ["../sidecars/gtaformats/dist/gtaformats"],   // Tauri appends -x86_64-pc-windows-msvc.exe
  "resources": {
    "../sidecars/gtaformats/dist/strings.txt": "strings.txt",
    "../sidecars/gtaformats/dist/ShadersGen9Conversion.xml": "ShadersGen9Conversion.xml",
    "../sidecars/gtaformats/dist/CodeWalker-Notice.txt": "CodeWalker-Notice.txt"
  }
}
```
- `externalBin` needs the file named `gtaformats-x86_64-pc-windows-msvc.exe`; `build.ps1` can emit that
  name too (tell me, or rename in the release script).
- The Rust client finds the exe **next to the app exe** (where Tauri puts external bins) or via
  `L911_GTAFORMATS`; in dev it uses `sidecars/gtaformats/dist/gtaformats.exe`. It is spawned with
  `tokio::process` (no `tauri-plugin-shell` needed, no shell capability to grant).
- CodeWalker reads `strings.txt` / `ShadersGen9Conversion.xml` **from the exe's folder**, so the resources
  must land next to it (top level of the install dir), not in `resources\`.
- `beforeBuildCommand` (or the release script) should run
  `powershell -ExecutionPolicy Bypass -File sidecars\gtaformats\build.ps1` first.

## 3. Decision: .NET runtime
`gtaformats.exe` is framework-dependent (5.1 MB) and needs the **.NET 10 runtime**. Options:
(a) NSIS installs/checks the .NET 10 Desktop Runtime; (b) build self-contained (`build.ps1 -SelfContained`,
~75 MB). Recommendation: (a) with a repair-section check (`sys.dotnet10`), falling back to (b) if the
installer must stay offline.

## 4. `ui/package.json` — `monaco-editor`
The editor and diff view use `monaco-editor` (local ESM build, no CDN; only `editor.worker` is loaded,
languages via Monarch highlighters). I added `"monaco-editor": "^0.58.0"` in a **separate commit** on my
branch (`chore(ui): add monaco-editor`) so you can take it or drop it; `pnpm-lock.yaml` changes with it.

## 5. i18n — Files strings live in a feature namespace
`ui/src/i18n/{en,ar}.json` are yours, so the Files UI registers its own i18next namespace `files` from
`ui/src/features/files/i18n/{en,ar}.json` and uses keys as `t("files:…")`. My own test
(`features/files/i18n.test.ts`) checks en/ar parity, empty strings and that every `files:` key used exists.
Either keep it that way, or move the strings under a `files` object in the global files and extend
`i18n.test.ts`'s key regex to accept `ns:key` — no component change needed in that case.

## 6. SYSTEM.md corrections (`docs/findings/files.md` §7)
- `visualsettings.dat` is not in `citizen\` by default; it comes from `update.rpf` and is created on demand.
- "corrupt = size zero" must exclude files that were already empty in the baseline (FiveM ships two).
- The baseline excludes `CitizenFX.ini`, `cef_console.txt`, `desktop.ini`, `*.log`.

## 7. Optional
- Convert `sidecars/gtaformats/vendor/CodeWalker` to a git submodule pinned at
  `485d56bec00262ed7fa472261cce7bbc6202b96e` (needs `.gitmodules` at the root). The fetch script already
  pins and checks the commit, so this is cosmetic.
- `Cargo.lock` changed on my branch for the new dependencies (`quick-xml 0.42`, `notify 8`,
  `windows-sys 0.61` features); no workspace `Cargo.toml` change was needed.
