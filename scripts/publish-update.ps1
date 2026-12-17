# Publishes a built installer as the current update of one channel on the update server.
#
#   powershell -ExecutionPolicy Bypass -File scripts\publish-update.ps1 -Variant distributable [-Notes "..."]
#
# Channels (the endpoint is baked into each build by tauri.conf.json / scripts\package.ps1):
#   distributable -> https://911bot.dev/downloads/911-launcher/latest.json            (public)
#   full          -> https://911bot.dev/downloads/911-launcher/full-659b5cc53513/latest.json (unlisted)
#
# Server: the `911-family` SSH host (key auth; ~/.ssh/config). Files go under
# C:\ProgramData\Cortex\public\downloads\911-launcher, which Caddy already serves at /downloads/*
# (no Caddy or Cortex change). The installer is uploaded first, then latest.json is swapped in last,
# so a client never sees a manifest that points at a missing file. Old installers are kept.
[CmdletBinding()]
param(
    [ValidateSet('full', 'distributable')][string]$Variant = 'distributable',
    [string]$Notes = '',
    [string]$SshHost = '911-family',
    [string]$BaseUrl = 'https://911bot.dev/downloads/911-launcher',
    [string]$RemoteRoot = 'C:/ProgramData/Cortex/public/downloads/911-launcher'
)
$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $PSScriptRoot
$channel = if ($Variant -eq 'full') { 'full-659b5cc53513' } else { '' }
$remoteDir = if ($channel) { "$RemoteRoot/$channel" } else { $RemoteRoot }
$url = if ($channel) { "$BaseUrl/$channel" } else { $BaseUrl }

$version = (Get-Content (Join-Path $Root 'src-tauri\tauri.conf.json') -Raw | ConvertFrom-Json).version
$out = Join-Path $Root "target\package\out\$Variant"
$setup = Get-ChildItem $out -Filter "*_${version}_x64-setup.exe" | Select-Object -First 1
if (-not $setup) { throw "no $Variant installer for $version in $out (run: pnpm package$(if ($Variant -eq 'distributable') { ':dist' }))" }
$sigPath = "$($setup.FullName).sig"
if (-not (Test-Path $sigPath)) { throw "updater signature missing: $sigPath" }
$remoteName = "911-Launcher_${version}_x64-setup.exe"
$hash = (Get-FileHash $setup.FullName -Algorithm SHA256).Hash

$manifest = [ordered]@{
    version   = $version
    notes     = $Notes
    pub_date  = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
    platforms = [ordered]@{
        'windows-x86_64' = [ordered]@{ signature = (Get-Content $sigPath -Raw).Trim(); url = "$url/$remoteName" }
    }
}
$tmp = Join-Path $env:TEMP "l911-latest-$Variant.json"
[IO.File]::WriteAllText($tmp, ($manifest | ConvertTo-Json -Depth 5), (New-Object Text.UTF8Encoding $false))

Write-Host "==> $Variant $version -> $url/" -ForegroundColor Cyan
# No pipes in remote commands: the server's default SSH shell is cmd.exe, which would take them.
ssh -o BatchMode=yes $SshHost "powershell -NoProfile -Command `$null = New-Item -ItemType Directory -Force '$remoteDir'"
if ($LASTEXITCODE -ne 0) { throw "ssh mkdir failed" }
scp -q -o BatchMode=yes $setup.FullName "${SshHost}:/$remoteDir/$remoteName"
if ($LASTEXITCODE -ne 0) { throw "upload of the installer failed" }
scp -q -o BatchMode=yes $tmp "${SshHost}:/$remoteDir/latest.json.tmp"
if ($LASTEXITCODE -ne 0) { throw "upload of latest.json failed" }
ssh -o BatchMode=yes $SshHost "powershell -NoProfile -Command Move-Item -Force '$remoteDir/latest.json.tmp' '$remoteDir/latest.json'"
if ($LASTEXITCODE -ne 0) { throw "swapping latest.json failed" }

# Verify over the public URL: the manifest and a byte-identical installer.
$live = Invoke-RestMethod "$url/latest.json" -Headers @{ 'Cache-Control' = 'no-cache' }
if ($live.version -ne $version) { throw "live latest.json says $($live.version), expected $version" }
$dl = Join-Path $env:TEMP "l911-verify-$remoteName"
Invoke-WebRequest $live.platforms.'windows-x86_64'.url -OutFile $dl -UseBasicParsing
$dlHash = (Get-FileHash $dl -Algorithm SHA256).Hash
Remove-Item $dl -Force
if ($dlHash -ne $hash) { throw "downloaded installer hash $dlHash != local $hash" }
Write-Host "published: $url/latest.json -> $version ($([math]::Round($setup.Length / 1MB, 1)) MB, sha256 $hash)" -ForegroundColor Green
