# Builds the gtaformats sidecar and publishes dist\gtaformats.exe (framework-dependent, win-x64, single file).
#   powershell -ExecutionPolicy Bypass -File sidecars\gtaformats\build.ps1 [-Test] [-SelfContained [-Trim partial|full] [-Compress]] [-Configuration Debug]
# Release packaging (scripts\package.ps1) uses -SelfContained -Trim partial -Compress: no .NET runtime needed
# on the user's machine; only framework assemblies are trimmed (CodeWalker keeps everything it reflects on).
# Needs: .NET 10 SDK, git (first run fetches CodeWalker into vendor\ via fetch-codewalker.ps1).
[CmdletBinding()]
param(
    [ValidateSet('Release', 'Debug')][string]$Configuration = 'Release',
    [switch]$Test,                 # also run the test suite
    [switch]$SelfContained,        # bundle the .NET runtime (much bigger; default is framework-dependent)
    [ValidateSet('none', 'partial', 'full')][string]$Trim = 'none',  # self-contained only: IL trimming mode
    [switch]$Compress,             # self-contained only: compress the single-file bundle
    [string]$OutDir                # default: sidecars\gtaformats\dist
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
if (-not $OutDir) { $OutDir = Join-Path $root 'dist' }

function Invoke-Step {
    param([string]$Name, [scriptblock]$Block)
    Write-Host "==> $Name"
    & $Block
    if ($LASTEXITCODE -ne 0) { throw "$Name failed (exit $LASTEXITCODE)" }
}

# 1. CodeWalker at the pinned commit (no-op when already there).
Invoke-Step 'fetch CodeWalker' { & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $root 'fetch-codewalker.ps1') }

# 2. Build (dev output: src\bin\<Config>\net10.0-windows\gtaformats.exe).
$proj = Join-Path $root 'src\gtaformats.csproj'
Invoke-Step "build ($Configuration)" { dotnet build $proj -c $Configuration -m:2 -nologo -v:minimal }

# 3. Publish a single-file exe. CodeWalker's two data files (strings.txt, ShadersGen9Conversion.xml)
#    stay as loose files next to it.
$sc = if ($SelfContained) { 'true' } else { 'false' }
$extra = @()
if ($SelfContained -and $Trim -ne 'none') {
    # partial: only assemblies marked trimmable (the framework) are trimmed; CodeWalker and gtaformats
    # stay whole, so CodeWalker's reflection over its own types keeps working.
    # (applied in gtaformats.csproj only; see the comment there)
    $extra += "-p:GtaformatsTrim=$Trim"
}
if ($SelfContained -and $Compress) { $extra += '-p:GtaformatsCompress=true' }
if (Test-Path $OutDir) { Remove-Item -Recurse -Force $OutDir }
Invoke-Step 'publish' {
    dotnet publish $proj -c $Configuration -r win-x64 --self-contained $sc -m:2 -nologo -v:minimal `
        -p:PublishSingleFile=true -p:DebugType=None -p:DebugSymbols=false @extra -o $OutDir
}

$exe = Join-Path $OutDir 'gtaformats.exe'
if (-not (Test-Path $exe)) { throw "publish did not produce $exe" }
# CodeWalker's copyright + third-party MIT notices ship with the binary.
Copy-Item (Join-Path $root 'vendor\CodeWalker\Notice.txt') (Join-Path $OutDir 'CodeWalker-Notice.txt') -Force
$size = (Get-Item $exe).Length
$total = (Get-ChildItem $OutDir -Recurse -File | Measure-Object Length -Sum).Sum
Write-Host ("gtaformats.exe: {0:N0} bytes ({1:N1} MB); dist total {2:N1} MB; self-contained={3} trim={4} compress={5}" -f $size, ($size / 1MB), ($total / 1MB), $sc, $Trim, [bool]$Compress)
Get-ChildItem $OutDir -File | ForEach-Object { Write-Host ("  {0,-32} {1,12:N0}" -f $_.Name, $_.Length) }

# 4. Optional tests (spawn the built exe as a child process; real-install tests skip without GTA V).
if ($Test) {
    Invoke-Step 'test' { dotnet test (Join-Path $root 'tests\gtaformats.Tests.csproj') -c $Configuration -m:2 -nologo }
}
