# gtaformats sidecar

`gtaformats.exe` — a .NET 10 console program on top of CodeWalker.Core that reads/writes GTA V formats
(RPF7, META/PSO/RBF ↔ XML, YTD → PNG, YDR → glTF, OIV) for the launcher. The contract is
[`PROTOCOL.md`](PROTOCOL.md) (line-delimited JSON over stdio).

## Build

```powershell
powershell -ExecutionPolicy Bypass -File sidecars\gtaformats\build.ps1          # fetch + build + publish dist\gtaformats.exe
powershell -ExecutionPolicy Bypass -File sidecars\gtaformats\build.ps1 -Test    # … and run the tests
dotnet test sidecars\gtaformats\tests                                           # tests only (builds what it needs)
```

- `fetch-codewalker.ps1` shallow-fetches the official `dexyfex/CodeWalker` at the pinned commit
  `485d56bec00262ed7fa472261cce7bbc6202b96e` into `vendor/CodeWalker` (git-ignored) and fails if `HEAD`
  differs. `build.ps1` runs it every time (no network when already pinned). Building without it fails with
  "CodeWalker sources not found … Run: fetch-codewalker.ps1".
- Dev output: `src\bin\<Config>\net10.0-windows\gtaformats.exe`. Published: `dist\gtaformats.exe`
  (framework-dependent win-x64 single file, ~5 MB; needs the .NET 10 runtime) plus `strings.txt` and
  `ShadersGen9Conversion.xml`, which CodeWalker reads from beside the exe — ship all three.
- `src/gtaformats.csproj` references `vendor/CodeWalker/CodeWalker.Core/CodeWalker.Core.csproj` directly
  (netstandard2.0 + SharpDX 4.2.0); it builds unchanged with the .NET 10 SDK. Vendor files are never edited.

## Tests

`tests/` (xunit) runs the built exe as a real child process over stdio, in temp folders only:
protocol (hello, ping, errors, pipelining, shutdown, EOF, `--idle`), RPF round trip (create with nested
dir + nested `.rpf`, list, extract, replace with/without `out`, delete, validate incl. corrupted copies,
write guard with a fake GTA folder), META (ymap XML → binary → XML, also via an archive), YTD (built from
XML + a DDS written by the test → list → PNG, pixels compared), YDR (built from XML → GLB, structure
parsed back), OIV (zip built by the test).

`RealInstallTests` are **real-install, read-only**: they run only if
`C:\Program Files\Rockstar Games\Grand Theft Auto V Legacy\GTA5.exe` exists (skipped otherwise). They
read `update\update.rpf` (list, extract, ytd/ydr/meta from it) and edit a temp *copy* of it; nothing is
written to the GTA folder (outputs and the keys cache go to `%TEMP%\gtaformats-tests`). One test copies
`update.rpf` (~1.9 GB) to temp and takes ~30 s.

## Licences

- CodeWalker © dexyfex — fetched at build time, not committed. The pinned commit has no `LICENSE` file;
  its `Notice.txt` carries the copyright and the MIT notices of bundled third-party code (e.g. Neodymium's
  GTA crypto). `build.ps1` copies it to `dist\CodeWalker-Notice.txt` so it ships with the exe. The NuGet
  `CodeWalker.Core` package is unofficial and not used. The repo has no licence that allows
  redistribution — see `docs/findings/files.md` §5 before shipping.
- `CodeWalker.Core/Utils/Fbx.cs` contains Hamish Milne's **GPL** FbxWriter; `FbxConverter.cs` uses it.
  [`Directory.Build.targets`](Directory.Build.targets) removes both from the CodeWalker.Core compile (MSBuild
  imports that file for the vendored project too). Nothing else references them; the build and all
  tests pass without them, so no GPL code is in the binary. FBX is not needed.
- `GTA5Keys` derives the keys from the user's own `GTA5.exe` (read-only) and CodeWalker's embedded
  `magic.dat`; only the AES key is cached (`--keys-cache`), never inside the GTA folder.

## Notes / guesses

- OIV `assembly.xml` handling is written from knowledge of OpenIV package format 2.x, not from a spec:
  `source` paths are taken as relative to `content/` (with a fallback to the package root, reported in
  `package_path`); `<licence>`/`<license>` both accepted; unknown elements are passed through.
- Editing an NG archive switches it (and its parent chain) to `open` encryption, as CodeWalker/OpenIV do;
  creating NG archives is not possible with CodeWalker (`rpf.encryption_unsupported`).
- Only GTA V Legacy (`GTA5.exe`) keys are supported; Enhanced is out of scope for FiveM.
