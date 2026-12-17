# Installs a built 911 Launcher installer per-user into a throw-away folder, launches it in a sandbox,
# checks that every bundled component resolves from the installed layout, takes the About screenshots,
# closes it and uninstalls it again.
#
#   powershell -ExecutionPolicy Bypass -File scripts\verify-install.ps1 [-Variant full|distributable]
#
# Safety:
# - per-user NSIS install (no UAC); /NS = no shortcuts; uninstalled at the end (also on failure).
# - the app runs with LOCALAPPDATA / APPDATA pointed at a sandbox folder: its database, settings,
#   journal and WebView2 profile stay there, and %APPDATA%\CitizenFX is not found, so no GTA path is
#   known and nothing in the FiveM / GTA folders is read for writing. FiveM is never started.
# - the elevated helper is never started (checked by presence and path only).
[CmdletBinding()]
param(
    [ValidateSet('full', 'distributable')][string]$Variant = 'full',
    [string]$Installer,                         # default: target\package\out\<variant>\*-setup.exe
    [string]$TestRoot = (Join-Path $env:TEMP "l911-install-test-$Variant"),
    [int]$Port = 9333,
    [string]$Screens = 'docs\screens\packaging'
)
$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $PSScriptRoot
if (-not $Installer) {
    $Installer = (Get-ChildItem (Join-Path $Root "target\package\out\$Variant") -Filter '*-setup.exe' | Select-Object -First 1).FullName
}
if (-not (Test-Path $Installer)) { throw "installer not found: $Installer" }
$running = Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.ProcessName -in @('911 Launcher', 'launcher-911') }
if ($running) { throw "a 911 Launcher instance is running (pid $($running.Id -join ', ')); single-instance would hand over to it" }

$InstallDir = Join-Path $TestRoot 'app'
$Sandbox = Join-Path $TestRoot 'sandbox'
if (Test-Path $TestRoot) { Remove-Item -Recurse -Force $TestRoot }
New-Item -ItemType Directory -Force $InstallDir, (Join-Path $Sandbox 'Local'), (Join-Path $Sandbox 'Roaming') | Out-Null
$report = Join-Path $TestRoot 'report.json'
$uninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\911 Launcher'
$proc = $null
# Tauri keeps the window-state file in the real roaming app-config folder (known-folder API, not the
# LOCALAPPDATA/APPDATA variables), shared with dev runs: saved here and put back afterwards.
$stateDir = Join-Path ([Environment]::GetFolderPath('ApplicationData')) 'app.l911.launcher'
$stateBackup = Join-Path $TestRoot 'window-state-backup'
New-Item -ItemType Directory -Force $stateBackup | Out-Null
if (Test-Path $stateDir) { Get-ChildItem $stateDir -Filter '.window-state*' -Force | Copy-Item -Destination $stateBackup -Force }
$result = [ordered]@{ installer = $Installer; installer_mb = [math]::Round((Get-Item $Installer).Length / 1MB, 1) }

try {
    # 1. Silent per-user install into the test folder (/D must be last and unquoted).
    Write-Host "==> install $([IO.Path]::GetFileName($Installer)) -> $InstallDir" -ForegroundColor Cyan
    $p = Start-Process -FilePath $Installer -ArgumentList '/S', '/NS', "/D=$InstallDir" -PassThru -Wait
    if ($p.ExitCode -ne 0) { throw "installer exit code $($p.ExitCode)" }
    $exe = Get-ChildItem $InstallDir -Filter '*.exe' | Where-Object { $_.Name -notin @('uninstall.exe', 'l911-helper.exe', 'gtaformats.exe') } | Select-Object -First 1
    if (-not $exe) { throw "app exe not found in $InstallDir" }
    $files = Get-ChildItem $InstallDir -Recurse -File | ForEach-Object { $_.FullName.Substring($InstallDir.Length + 1) }
    $result.installed_files = $files
    $result.installed_mb = [math]::Round(((Get-ChildItem $InstallDir -Recurse -File | Measure-Object Length -Sum).Sum) / 1MB, 1)
    $result.uninstall_key = Test-Path $uninstallKey
    Write-Host "installed $($files.Count) files ($($result.installed_mb) MB):"
    $files | ForEach-Object { Write-Host "  $_" }

    # 2. Launch sandboxed, with the WebView2 DevTools port open for the checks.
    $psi = New-Object Diagnostics.ProcessStartInfo $exe.FullName
    $psi.UseShellExecute = $false
    $psi.WorkingDirectory = $InstallDir
    $psi.EnvironmentVariables['LOCALAPPDATA'] = Join-Path $Sandbox 'Local'
    $psi.EnvironmentVariables['APPDATA'] = Join-Path $Sandbox 'Roaming'
    $psi.EnvironmentVariables['WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS'] = "--remote-debugging-port=$Port"
    $proc = [Diagnostics.Process]::Start($psi)
    Write-Host "==> launched $($exe.Name) (pid $($proc.Id)), sandbox $Sandbox" -ForegroundColor Cyan

    # 3. Checks + screenshots through the running app.
    Push-Location $Root
    try {
        node scripts\verify-installed-app.mjs --port $Port --out $Screens --report $report --variant $Variant
        $result.checks_exit = $LASTEXITCODE
    } finally { Pop-Location }
    $result.app_alive_after_checks = -not $proc.HasExited
} finally {
    # 4. Close the app we started (and its children: WebView2, gtaformats), then uninstall.
    if ($proc -and -not $proc.HasExited) {
        & taskkill.exe /PID $proc.Id /T /F | Out-Null
        $proc.WaitForExit(10000) | Out-Null
    }
    Start-Sleep -Seconds 2
    $un = Join-Path $InstallDir 'uninstall.exe'
    if (Test-Path $un) {
        Write-Host '==> uninstall' -ForegroundColor Cyan
        Start-Process -FilePath $un -ArgumentList '/S' -Wait | Out-Null
        # The NSIS uninstaller re-launches itself from %TEMP%; wait for it to finish removing files.
        for ($i = 0; $i -lt 60 -and (Test-Path $un); $i++) { Start-Sleep -Seconds 1 }
    }
    if (Test-Path $stateDir) { Get-ChildItem $stateDir -Filter '.window-state*' -Force | Remove-Item -Force }
    Get-ChildItem $stateBackup -Force -ErrorAction SilentlyContinue | Copy-Item -Destination $stateDir -Force
    $left = if (Test-Path $InstallDir) { @(Get-ChildItem $InstallDir -Recurse -File) } else { @() }
    $result.uninstalled = -not (Test-Path $un)
    $result.files_left = $left | ForEach-Object { $_.FullName }
    $result.uninstall_key_left = Test-Path $uninstallKey
    $result | ConvertTo-Json -Depth 4 | Set-Content (Join-Path $TestRoot 'install.json')
    Write-Host ($result | ConvertTo-Json -Depth 4)
}
if ($result.checks_exit -ne 0) { throw 'installed-app checks failed (see report.json)' }
if (-not $result.uninstalled -or $result.uninstall_key_left) { throw 'uninstall left the app behind' }
Write-Host "verified: $Variant installer; report $report" -ForegroundColor Green
