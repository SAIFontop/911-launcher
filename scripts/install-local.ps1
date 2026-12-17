# Installs the newest local build of a variant on this PC (per-user) as soon as 911 Launcher is closed,
# then starts it.   powershell -ExecutionPolicy Bypass -File scripts\install-local.ps1 [-Variant full]
param([ValidateSet('full', 'distributable')][string]$Variant = 'full')
$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $PSScriptRoot
$setup = Get-ChildItem (Join-Path $Root "target\package\out\$Variant") -Filter '*-setup.exe' | Sort-Object LastWriteTime | Select-Object -Last 1
if (-not $setup) { throw "no $Variant installer; run pnpm package" }
if (Get-Process launcher-911 -ErrorAction SilentlyContinue) {
    Write-Host 'Close 911 Launcher (tray icon > Quit). Waiting...' -ForegroundColor Yellow
    while (Get-Process launcher-911 -ErrorAction SilentlyContinue) { Start-Sleep -Milliseconds 500 }
}
Write-Host "Installing $($setup.Name)..." -ForegroundColor Cyan
Start-Process -FilePath $setup.FullName -ArgumentList '/S' -Wait
$exe = Join-Path $env:LOCALAPPDATA '911 Launcher\launcher-911.exe'
Start-Process -FilePath $exe
Write-Host "Installed and started: $exe" -ForegroundColor Green
