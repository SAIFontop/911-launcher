<div align="center">

<img src="docs/911-family-logo.png" width="128" alt="911 Family">

# 911 Launcher

**A premium FiveM launcher by 911 Family.**
Find a server, check your game, fix what is broken and play. One window, one button.

[![Discord](https://img.shields.io/discord/1088100548160528404?label=911%20Family&logo=discord&logoColor=white&color=5865F2)](https://discord.gg/c91)
![Windows 10/11](https://img.shields.io/badge/Windows-10%20%2F%2011-0078D4?logo=windows&logoColor=white)
![Tauri 2](https://img.shields.io/badge/Tauri-2-24C8DB?logo=tauri&logoColor=white)
![Rust](https://img.shields.io/badge/Rust-1.96-000000?logo=rust&logoColor=white)
![React 19](https://img.shields.io/badge/React-19-149ECA?logo=react&logoColor=white)

English · [العربية](#العربية)

<img src="docs/screens/readme/play-en.png" alt="911 Launcher: the Play screen" width="900">

</div>

## Features

| | |
|---|---|
| **Play** | One PLAY button with a READY check before every join: game build, mods, cache, VRAM and recent crashes. Graphics profiles per server. |
| **Servers** | The full FiveM server list with live ping, country, language, framework and route filters, favourites, change alerts and an auto-queue that joins when a slot frees up. Server IPs are resolved from the FiveM log. |
| **Mods** | Install, toggle and profile mods. Every install is all-or-nothing, conflicts are detected and `sv_pureLevel` is respected. Weapon and graphics editors work on the game's own data files. No ReShade, no ready-made packs. |
| **Files** | Browse and edit FiveM and CitizenFX files with live watching, visual editors and automatic backups before every change. |
| **Repair** | One scan, results ordered by severity, a one-click fix for each, "what will change" shown first and an undo for every fix. Light and deep cache cleaning; your game files are never touched. |
| **Crashes** | Detects every crash, reads the dump and logs, and tells you what crashed, why and how to fix it. |
| **Performance** | Frame-time capture through Intel PresentMon, benchmarks and tweaks. |
| **Stats** | Play time, sessions and history per server. |
| **Built in** | Arabic and English with full right-to-left layout, signed self-updates, tray mode, sounds, Ctrl+K command palette. |

<table>
<tr>
<td><img src="docs/screens/readme/repair-en.png" alt="Repair"></td>
<td><img src="docs/screens/readme/mods-en.png" alt="Mods"></td>
</tr>
<tr>
<td><img src="docs/screens/readme/crashes-en.png" alt="Crashes"></td>
<td><img src="docs/screens/readme/settings-en.png" alt="Settings"></td>
</tr>
</table>

## Download

Get the latest installer from **[Releases](../../releases/latest)**: `911 Launcher_<version>_x64-setup.exe`.

- Installs per user. No administrator rights needed for the launcher itself.
- Updates are signed; the launcher refuses any update whose signature does not match.
- Needs Windows 10 or 11 (x64) with WebView2, which Windows already includes.

## Build from source

Requirements: Rust (pinned in `rust-toolchain.toml`), Visual Studio C++ build tools, Node 22+, pnpm 11. The full build also needs the .NET 10 SDK.

```powershell
pnpm install
pnpm dev                 # run with hot reload
pnpm package:fast        # installer, fast link (test builds)
pnpm package:dist        # installer without CodeWalker, the one that is published
```

Checks:

```powershell
pnpm typecheck; pnpm test
cargo clippy --workspace -- -D warnings
cargo test --workspace
```

How it is built: `docs/SYSTEM.md` (engine), `docs/DESIGN.md` (look), `docs/PLAN.md` (plan).

### Layout

```
src-tauri/            app shell: window, tray, updater, registers every section
crates/l911-core      paths, game watcher, preflight, backups, settings, events
crates/l911-<section> one Tauri plugin per section (servers, mods, files, repair, crash, perf, stats)
crates/l911-helper    elevated helper: fixed command list over a user-only named pipe
ui/                   React 19 + TypeScript + Tailwind 4; ui/src/features/<section>
sidecars/gtaformats   .NET 10 RPF/meta reader (full build only)
rules/, schemas/      crash rules and data schemas
```

## Third-party

- [PresentMon](https://github.com/GameTechDev/PresentMon) by Intel (MIT), shipped pinned by hash.
- [IP Geolocation by DB-IP](https://db-ip.com) (CC BY 4.0).
- [CodeWalker](https://github.com/dexyfex/CodeWalker) by dexyfex powers the RPF browser in the **full** build only. It is not part of the published installer.
- Every package and its licence is listed in the app under **About › Open source**.

911 Launcher is not affiliated with or endorsed by Cfx.re, Rockstar Games or Take-Two Interactive.

## License

© 2026 911 Family. All rights reserved. The code is public to read; copying it or releasing builds needs written permission. See [LICENSE](LICENSE).

## Community

Questions, bugs and ideas: **[discord.gg/c91](https://discord.gg/c91)** or [open an issue](../../issues/new/choose).

---

<div dir="rtl">

## العربية

**911 Launcher** لانشر FiveM فاخر من **911 فاميلي**: تلقى السيرفر، تفحص لعبتك، تصلح اللي خربان وتلعب. نافذة وحدة وزر واحد.

- **اللعب:** زر PLAY واحد، وقبل كل دخول يفحص البلد والمودات والكاش والـ VRAM والكراشات الأخيرة.
- **السيرفرات:** كل سيرفرات FiveM مع البنق والفلاتر والمفضلة وتنبيه التغييرات وطابور تلقائي يدخلك أول ما يفضى مكان. الـ IP ينقرا من سجل FiveM.
- **المودات:** تركيب وتشغيل وإيقاف وبروفايلات، كشف التعارضات واحترام `sv_pureLevel`، ومحررات للأسلحة والجرافيكس من ملفات اللعبة نفسها.
- **الملفات:** تصفح وتعديل ملفات FiveM و CitizenFX مع نسخة احتياطية قبل كل تعديل.
- **الإصلاح:** فحص واحد، وإصلاح بضغطة مع تراجع لكل إصلاح، وتنظيف الكاش بدون ما تنلمس ملفات لعبتك.
- **الكراش:** يقرا الكراش ويقولك شو صار وليش وكيف تصلحه.
- **الأداء والإحصائيات:** قياس الفريمات، ووقت اللعب والجلسات لكل سيرفر.
- عربي وإنجليزي كامل، تحديثات موقعة، تشغيل جنب الساعة، أصوات، وبحث سريع بـ Ctrl+K.

التحميل من **[Releases](../../releases/latest)**، والدعم في **[discord.gg/c91](https://discord.gg/c91)**.

<img src="docs/screens/readme/play-ar.png" alt="911 Launcher بالعربي" width="900">

</div>
