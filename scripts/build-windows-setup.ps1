# Build mahcode-<version>-x86_64-pc-windows-msvc-setup.exe. Run it after
# scripts/package-windows.ps1, which builds mahcode.exe. Used by
# .github/workflows/release.yml and windows-installer.yml
# (both through windows-package.yml).
# -Version builds a setup that calls itself another version, for testing upgrades.
param([string]$OutDir = '.', [string]$Version)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$target = 'x86_64-pc-windows-msvc'
$root = Split-Path -Parent $PSScriptRoot
$OutDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutDir)
Set-Location $root

# Inno Setup, pinned. Change both lines together.
$innoVersion = '6.7.4'
$innoSha256 = 'a549929319f9120716677c685535ca4671e4b937b5fdc87e2585f32d8eb30e8c'

$exe = Join-Path $root "target\$target\release\mahcode.exe"
if (-not (Test-Path $exe)) { throw "$exe not found; run scripts/package-windows.ps1 first" }

$env:RUSTFLAGS = '-C target-feature=+crt-static'
& cargo build --release --locked --manifest-path windows/Cargo.toml --target $target
if ($LASTEXITCODE -ne 0) { throw "building the launcher failed with exit code $LASTEXITCODE" }
$launcher = Join-Path $root "windows\target\$target\release\mahcode-launcher.exe"
& (Join-Path $PSScriptRoot 'check-windows-runtime.ps1') $launcher
& (Join-Path $PSScriptRoot 'sign-windows.ps1') $launcher

# A runner may bring some Inno Setup; the pinned one is installed regardless.
$inno = Join-Path $root "target\inno-setup-$innoVersion"
$iscc = Join-Path $inno 'ISCC.exe'
if (-not (Test-Path $iscc)) {
    $download = Join-Path $root "target\innosetup-$innoVersion.exe"
    $tag = 'is-' + ($innoVersion -replace '\.', '_')
    Invoke-WebRequest "https://github.com/jrsoftware/issrc/releases/download/$tag/innosetup-$innoVersion.exe" `
        -OutFile $download -UseBasicParsing
    $actual = (Get-FileHash -Algorithm SHA256 $download).Hash.ToLowerInvariant()
    if ($actual -ne $innoSha256) { throw "Inno Setup download has checksum $actual, expected $innoSha256" }
    $install = Start-Process $download -Wait -PassThru -ArgumentList `
        '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/CURRENTUSER', '/PORTABLE=1', "/DIR=`"$inno`""
    if ($install.ExitCode -ne 0 -or -not (Test-Path $iscc)) { throw "installing Inno Setup failed ($($install.ExitCode))" }
}

# (PowerShell variables ignore case: $version is the parameter.)
if (-not $Version) { $Version = (Get-Content -Raw (Join-Path $root 'VERSION')).Trim() }
$name = "mahcode-$version-$target-setup"
New-Item -ItemType Directory -Force $OutDir | Out-Null
& $iscc /Qp "/DAppVersion=$version" "/DBinDir=$(Split-Path $exe)" "/DLauncherDir=$(Split-Path $launcher)" `
    "/O$OutDir" "/F$name" (Join-Path $root 'windows\mahcode.iss')
if ($LASTEXITCODE -ne 0) { throw "ISCC failed with exit code $LASTEXITCODE" }
$setup = Join-Path $OutDir "$name.exe"
& (Join-Path $PSScriptRoot 'sign-windows.ps1') $setup
Write-Output "Built $setup ($([math]::Round((Get-Item $setup).Length / 1MB, 1)) MB)"
