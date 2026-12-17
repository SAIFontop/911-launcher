# Fetches the official CodeWalker sources (dexyfex/CodeWalker) at the pinned commit into vendor/CodeWalker.
# Read-only use of the upstream repo; vendor/ is git-ignored. Re-running is safe (no-op when already pinned).
#   powershell -ExecutionPolicy Bypass -File sidecars/gtaformats/fetch-codewalker.ps1
[CmdletBinding()]
param(
    [string]$Repo = 'https://github.com/dexyfex/CodeWalker.git',
    [string]$Sha  = '485d56bec00262ed7fa472261cce7bbc6202b96e'
)
$ErrorActionPreference = 'Stop'
$root   = Split-Path -Parent $MyInvocation.MyCommand.Path
$vendor = Join-Path $root 'vendor'
$dest   = Join-Path $vendor 'CodeWalker'

function Invoke-Git {
    param([Parameter(ValueFromRemainingArguments = $true)][string[]]$GitArgs)
    & git -C $dest @GitArgs
    if ($LASTEXITCODE -ne 0) { throw "git $($GitArgs -join ' ') failed (exit $LASTEXITCODE)" }
}

if (-not (Get-Command git -ErrorAction SilentlyContinue)) { throw 'git is not on PATH' }
New-Item -ItemType Directory -Force -Path $dest | Out-Null

if (Test-Path (Join-Path $dest '.git')) {
    $head = (& git -C $dest rev-parse HEAD 2>$null)
    if ($LASTEXITCODE -eq 0 -and $head -eq $Sha) {
        Write-Host "CodeWalker already at $Sha"
        exit 0
    }
} else {
    Invoke-Git init --quiet
}

$remotes = (& git -C $dest remote)
if ($remotes -contains 'origin') { Invoke-Git remote set-url origin $Repo } else { Invoke-Git remote add origin $Repo }

Write-Host "Fetching $Repo @ $Sha (shallow)..."
Invoke-Git fetch --depth 1 --quiet origin $Sha
Invoke-Git -c advice.detachedHead=false checkout --force --quiet FETCH_HEAD

$head = (& git -C $dest rev-parse HEAD).Trim()
if ($head -ne $Sha) {
    Write-Error "CodeWalker HEAD is $head, expected $Sha"
    exit 1
}
Write-Host "CodeWalker checked out at $head in $dest"
