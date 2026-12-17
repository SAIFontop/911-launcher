# Downloads the pinned PresentMon from Intel's official GitHub release and verifies its SHA-256.
# Usage: powershell -ExecutionPolicy Bypass -File sidecars/presentmon/fetch.ps1 [-WithTestTrace]
#   -WithTestTrace  also fetches Intel's recorded ETW trace Tests/Gold/test_case_5.etl (used by the
#                   helper's forwarding test; PresentMon replays it without elevation).
param([switch]$WithTestTrace)
$ErrorActionPreference = 'Stop'
$Version = '2.6.1'
$Exe = "PresentMon-$Version-x64.exe"
$Sha256 = '809c339627136cb618b1c702a330045614d90bed42a9a4c74f0d817d8142845a'
$Url = "https://github.com/GameTechDev/PresentMon/releases/download/v$Version/$Exe"
$Bin = Join-Path $PSScriptRoot 'bin'
New-Item -ItemType Directory -Force $Bin | Out-Null
$Out = Join-Path $Bin $Exe

function Test-Hash($path, $want) { (Get-FileHash -Algorithm SHA256 $path).Hash.ToLower() -eq $want }

if (-not ((Test-Path $Out) -and (Test-Hash $Out $Sha256))) {
    $tmp = "$Out.download"
    Invoke-WebRequest -UseBasicParsing -Uri $Url -OutFile $tmp
    if (-not (Test-Hash $tmp $Sha256)) { Remove-Item $tmp; throw "checksum mismatch for $Url" }
    Move-Item -Force $tmp $Out
}
$sig = Get-AuthenticodeSignature $Out
if ($sig.Status -ne 'Valid' -or $sig.SignerCertificate.Subject -notmatch 'O=Intel Corporation') {
    throw "unexpected signature on ${Out}: $($sig.Status) $($sig.SignerCertificate.Subject)"
}
Write-Output "ok  $Out"

if ($WithTestTrace) {
    $Etl = Join-Path $Bin 'test_case_5.etl'
    $EtlSha = '001a0e76bde26a189e723b30a89187b596999a3c850d204ce5129e9a1d861744'
    $EtlUrl = "https://raw.githubusercontent.com/GameTechDev/PresentMon/v$Version/Tests/Gold/test_case_5.etl"
    if (-not ((Test-Path $Etl) -and (Test-Hash $Etl $EtlSha))) {
        Invoke-WebRequest -UseBasicParsing -Uri $EtlUrl -OutFile "$Etl.download"
        if (-not (Test-Hash "$Etl.download" $EtlSha)) { Remove-Item "$Etl.download"; throw "checksum mismatch for $EtlUrl" }
        Move-Item -Force "$Etl.download" $Etl
    }
    Write-Output "ok  $Etl"
}
