# Build the Windows release archive: mahcode-<version>-x86_64-pc-windows-msvc.zip.
# Run by .github/workflows/release.yml and windows-installer.yml, so that the
# tested file is built exactly like the released one. Needs Rust, Node and the
# Visual C++ build tools.
param([string]$OutDir = '.')

$ErrorActionPreference = 'Stop'
$target = 'x86_64-pc-windows-msvc'
$root = Split-Path -Parent $PSScriptRoot
$OutDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutDir)
Set-Location $root

function Invoke-Checked([string]$program) {
    & $program @args
    if ($LASTEXITCODE -ne 0) { throw "$program $args failed with exit code $LASTEXITCODE" }
}

# Lets `mahcode update` know that this is a release binary.
$env:MAHCODE_RELEASE_BUILD = '1'
# The C runtime is linked in, so a fresh Windows needs no Visual C++ package.
# The speech engine is built by CMake, which has to be told separately.
$env:RUSTFLAGS = '-C target-feature=+crt-static'
$env:TRANSCRIBE_CMAKE_ARGS = '-DGGML_NATIVE=OFF -DCMAKE_POLICY_DEFAULT_CMP0091=NEW -DCMAKE_MSVC_RUNTIME_LIBRARY=MultiThreaded'

# npm.cmd: the npm.ps1 that PowerShell would pick garbles the arguments.
Invoke-Checked npm.cmd --prefix frontend ci
Invoke-Checked npm.cmd --prefix frontend run build
Invoke-Checked cargo build --release --locked --bin mahcode --target $target

$exe = Join-Path $root "target\$target\release\mahcode.exe"

# Fail the build if the program would need a runtime Windows does not ship.
$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
$dumpbin = & $vswhere -latest -products '*' -find 'VC\Tools\MSVC\**\bin\Hostx64\x64\dumpbin.exe' |
    Select-Object -First 1
if (-not $dumpbin) { throw 'dumpbin.exe not found, cannot check the runtime dependencies' }
$needed = & $dumpbin /nologo /dependents $exe | ForEach-Object { $_.Trim() } | Where-Object { $_ -match '\.dll$' }
Write-Output "DLLs used: $($needed -join ', ')"
$extra = $needed | Where-Object { $_ -match '^(vcruntime|msvcp|msvcr|vcomp|concrt|ucrtbase|api-ms-win-crt)' }
if ($extra) { throw "mahcode.exe needs a runtime that a fresh Windows may not have: $($extra -join ', ')" }

$version = (Get-Content -Raw (Join-Path $root 'VERSION')).Trim()
$name = "mahcode-$version-$target"
$stage = Join-Path $root "target\package\$name"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force $stage, $OutDir | Out-Null
Copy-Item $exe, (Join-Path $root 'README.md') $stage
foreach ($license in 'LICENSE', 'LICENSE-MIT', 'LICENSE-APACHE') {
    if (Test-Path $license) { Copy-Item $license $stage }
}
$zip = Join-Path $OutDir "$name.zip"
Compress-Archive -Path $stage -DestinationPath $zip -Force
Write-Output "Packaged $zip ($([math]::Round((Get-Item $zip).Length / 1MB, 1)) MB)"
