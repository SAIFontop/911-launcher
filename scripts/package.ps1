# Builds the 911 Launcher Windows installer (NSIS, per-user) with every runtime component bundled.
#
#   powershell -ExecutionPolicy Bypass -File scripts\package.ps1                         # full (local) build
#   powershell -ExecutionPolicy Bypass -File scripts\package.ps1 -Variant distributable  # without gtaformats
#   (or: pnpm package / pnpm package:dist)
#
# Variants (docs/findings/packaging.md):
#   full           bundles gtaformats (CodeWalker). CodeWalker's terms do not grant redistribution, so this
#                  build is for local use until the user decides (docs/requests/files.md §1).
#   distributable  cargo feature `distributable`, no gtaformats: the RPF browser and "create from the
#                  game" in the files section show "not included in this build"; everything else works.
#
# Steps: PresentMon (pinned hash + Intel signature) → l911-helper (release) → gtaformats (self-contained,
# framework-only trimming, compressed; offline test suite run against the published exe) → licence list
# → stage under target\package\stage-<variant> → generated overlay config → `tauri build` (signed updater
# artifacts with the key in %USERPROFILE%\.l911\updater.key) → target\package\out\<variant>\.
#
# A plain `pnpm tauri build` (no overlay) produces an installer WITHOUT the helper, PresentMon,
# gtaformats and the licence list: always ship from this script.
[CmdletBinding()]
param(
    [ValidateSet('full', 'distributable')][string]$Variant = 'full',
    [switch]$SkipSidecarTests,      # skip the gtaformats offline suite against the published exe
    # Thin LTO + 16 codegen units instead of fat LTO + 1: the final link uses every core
    # (~3-5 min instead of ~15). Same features; the exe is a few % larger. For test builds.
    [switch]$Fast,
    [string]$SigningKey = (Join-Path $env:USERPROFILE '.l911\updater.key')
)
$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $PSScriptRoot
$Pkg = Join-Path $Root 'target\package'
$Stage = Join-Path $Pkg "stage-$Variant"
$Out = Join-Path $Pkg "out\$Variant"
$PresentMonExe = 'PresentMon-2.6.1-x64.exe'

function Invoke-Step {
    param([string]$Name, [scriptblock]$Block)
    Write-Host "==> $Name" -ForegroundColor Cyan
    & $Block
    if ($LASTEXITCODE -ne 0) { throw "$Name failed (exit $LASTEXITCODE)" }
}
function Format-MB([long]$bytes) { '{0:N1} MB' -f ($bytes / 1MB) }

Push-Location $Root
if ($Fast) {
    $env:CARGO_PROFILE_RELEASE_LTO = 'thin'
    $env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS = '16'
    Write-Host '==> fast build: thin LTO, 16 codegen units' -ForegroundColor Yellow
}
try {
    if (-not (Test-Path $SigningKey)) {
        throw "updater signing key not found at $SigningKey (generate: pnpm tauri signer generate --ci -p `"`" -w `"$SigningKey`")"
    }
    if (Test-Path $Stage) { Remove-Item -Recurse -Force $Stage }
    New-Item -ItemType Directory -Force $Stage, $Out | Out-Null

    # 1. PresentMon: downloaded once from Intel's release, SHA-256 + Authenticode checked by fetch.ps1.
    Invoke-Step 'PresentMon (pinned)' { & powershell -NoProfile -ExecutionPolicy Bypass -File sidecars\presentmon\fetch.ps1 }
    New-Item -ItemType Directory -Force (Join-Path $Stage 'presentmon') | Out-Null
    Copy-Item (Join-Path $Root "sidecars\presentmon\bin\$PresentMonExe") (Join-Path $Stage "presentmon\$PresentMonExe")

    # 2. Elevated helper (installed next to the app; the app starts it through UAC only when needed).
    Invoke-Step 'l911-helper (release)' { cargo build --release --locked -p l911-helper }
    Copy-Item (Join-Path $Root 'target\release\l911-helper.exe') $Stage

    # 3. gtaformats: self-contained so users need no .NET 10 runtime; framework-only trimming.
    if ($Variant -eq 'full') {
        $gf = Join-Path $Pkg 'gtaformats'
        Invoke-Step 'gtaformats (self-contained, trimmed)' {
            & powershell -NoProfile -ExecutionPolicy Bypass -File sidecars\gtaformats\build.ps1 -SelfContained -Trim partial -Compress -OutDir $gf
        }
        if (-not $SkipSidecarTests) {
            # Offline suite only: RealInstallTests read the user's GTA V files and stay out of packaging.
            $env:GTAFORMATS_EXE = Join-Path $gf 'gtaformats.exe'
            try {
                Invoke-Step 'gtaformats tests (published exe)' {
                    dotnet test sidecars\gtaformats\tests\gtaformats.Tests.csproj -c Release -m:2 -nologo -v:minimal --filter 'FullyQualifiedName!~RealInstallTests'
                }
            } finally { Remove-Item Env:GTAFORMATS_EXE -ErrorAction SilentlyContinue }
        }
        foreach ($f in 'gtaformats.exe', 'strings.txt', 'ShadersGen9Conversion.xml', 'CodeWalker-Notice.txt') {
            Copy-Item (Join-Path $gf $f) $Stage
        }
    }

    # 4. Third-party licences (JSON for the About screen + full notices).
    Invoke-Step 'licences' { node scripts\gen-licenses.mjs --variant $Variant --out "target\package\stage-$Variant\licenses" }

    # 5. Overlay config: every staged file → the same relative path in the install folder (= Tauri's
    #    resource dir on Windows, next to the app exe, where core/files/helper look).
    $resources = [ordered]@{}
    Get-ChildItem $Stage -Recurse -File | Sort-Object FullName | ForEach-Object {
        $rel = $_.FullName.Substring($Stage.Length + 1).Replace('\', '/')
        $resources["../target/package/stage-$Variant/$rel"] = $rel
    }
    $overlay = [ordered]@{ bundle = [ordered]@{ createUpdaterArtifacts = $true; resources = $resources } }
    # Update channels (scripts/publish-update.ps1): distributable builds read the public channel from
    # tauri.conf.json; full builds (CodeWalker inside, not redistributable) read an unlisted channel so a
    # full install never updates itself into a build without gtaformats, and the full build is not public.
    if ($Variant -eq 'full') {
        $overlay.plugins = [ordered]@{ updater = [ordered]@{ endpoints = @("https://911bot.dev/downloads/911-launcher/full-659b5cc53513/latest.json") } }
    }
    $overlayPath = Join-Path $Pkg "tauri.$Variant.conf.json"
    # UTF-8 without BOM (Windows PowerShell's -Encoding utf8 writes one; the Tauri CLI rejects it).
    [IO.File]::WriteAllText($overlayPath, ($overlay | ConvertTo-Json -Depth 5), (New-Object Text.UTF8Encoding $false))
    Write-Host "staged $($resources.Count) files:"
    $resources.Values | ForEach-Object { Write-Host "  $_" }

    # 6. tauri build: signed updater artifacts; build metadata for the About screen.
    $sha = (git rev-parse --short=10 HEAD).Trim()
    if (git status --porcelain --untracked-files=no) { $sha = "$sha-dirty" }
    $env:L911_GIT_SHA = $sha
    $env:L911_BUILD_DATE = (Get-Date).ToUniversalTime().ToString('yyyy-MM-dd')
    $env:TAURI_SIGNING_PRIVATE_KEY = (Get-Content -Raw $SigningKey).Trim()
    $pwFile = "$SigningKey.password"
    $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = if (Test-Path $pwFile) { (Get-Content -Raw $pwFile).Trim() } else { '' }
    $tauriArgs = @('tauri', 'build', '--ci', '--config', $overlayPath)
    if ($Variant -eq 'distributable') { $tauriArgs += @('--features', 'distributable') }
    try {
        Invoke-Step "tauri build ($Variant)" { pnpm @tauriArgs }
    } finally {
        Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY, Env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD -ErrorAction SilentlyContinue
    }

    # 7. Collect the installer (+ updater signature) per variant.
    $nsis = Join-Path $Root 'target\release\bundle\nsis'
    $setup = Get-ChildItem $nsis -Filter '*-setup.exe' | Sort-Object LastWriteTime | Select-Object -Last 1
    if (-not $setup) { throw "no installer in $nsis" }
    Get-ChildItem $Out -File -ErrorAction SilentlyContinue | Remove-Item -Force
    Copy-Item $setup.FullName $Out
    if (Test-Path "$($setup.FullName).sig") { Copy-Item "$($setup.FullName).sig" $Out }
    $stageSize = (Get-ChildItem $Stage -Recurse -File | Measure-Object Length -Sum).Sum
    $appExe = Get-Item (Join-Path $Root 'target\release\launcher-911.exe')
    Write-Host ''
    Write-Host "installer : $(Join-Path $Out $setup.Name)  ($(Format-MB $setup.Length))" -ForegroundColor Green
    Write-Host "app exe   : $(Format-MB $appExe.Length); bundled components: $(Format-MB $stageSize)"
    Write-Host "build     : $sha, $env:L911_BUILD_DATE, variant $Variant"
} finally {
    Remove-Item Env:L911_GIT_SHA, Env:L911_BUILD_DATE -ErrorAction SilentlyContinue
    Pop-Location
}
