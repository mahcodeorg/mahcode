# Install or upgrade mahcode (the server with its web page) from GitHub Releases.
# Needs no administrator rights. Works in Windows PowerShell 5.1 and PowerShell 7.
#
# Usage:
#   irm https://raw.githubusercontent.com/mahcodeorg/mahcode/main/scripts/install.ps1 | iex
#
# Optional environment variables:
#   MAHCODE_VERSION       Specific version to install (e.g. 1.9.0 or v1.9.0); default: the
#                         newest release that has a Windows download
#   MAHCODE_INSTALL_DIR   Folder for mahcode.exe; default: %LOCALAPPDATA%\Programs\mahcode
#   MAHCODE_RELEASES_URL  Another release source (mirrors and tests)
#
# Nothing is started, no autostart is set up and no running program is stopped.
# Everything is inside one script block, so that a download that is cut off half
# way runs nothing, and so that `irm | iex` leaves nothing behind in the session.
# `exit` is used only when this runs as a saved file: with `irm | iex` it would
# close the window the command was pasted into.

& {
    param([bool]$fromFile)
    $ErrorActionPreference = 'Stop'
    # The progress bar makes downloads in Windows PowerShell 5.1 very slow.
    $ProgressPreference = 'SilentlyContinue'
    $repo = 'mahcodeorg/mahcode'
    $target = 'x86_64-pc-windows-msvc'

    function Get-Sha256([string]$path) {
        $stream = [System.IO.File]::OpenRead($path)
        try {
            $hash = [System.Security.Cryptography.SHA256]::Create().ComputeHash($stream)
        } finally {
            $stream.Dispose()
        }
        ([System.BitConverter]::ToString($hash) -replace '-', '').ToLowerInvariant()
    }

    function Save-Url([string]$url, [string]$path) {
        try {
            Invoke-WebRequest -Uri $url -OutFile $path -UseBasicParsing
        } catch {
            throw "Download of $url failed: $($_.Exception.Message)"
        }
    }

    # Version of the installed program, or nothing when there is none.
    function Get-InstalledVersion([string]$exe) {
        if (-not (Test-Path -LiteralPath $exe)) { return }
        try { $reported = [string](& $exe --version) } catch { return }
        if ($reported -match '(\d+\.\d+\.\d+)') { return [version]$Matches[1] }
    }

    # Checksum of $asset in the release's SHA256SUMS, or nothing when not listed.
    function Get-ListedSha([string]$downloads, [string]$asset, [string]$work) {
        $sums = Join-Path $work 'SHA256SUMS'
        Save-Url "$downloads/SHA256SUMS" $sums
        foreach ($line in Get-Content -LiteralPath $sums) {
            $sha, $name = $line.Trim() -split '\s+', 2
            if ($name -and ($name -replace '^\*', '' -replace '^\./', '') -eq $asset) { return $sha.ToLowerInvariant() }
        }
    }

    # An installation made by the setup file shows its version under
    # Settings > Apps; keep that right.
    function Update-SetupEntry([string]$dir, [string]$version) {
        $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey(
            'Software\Microsoft\Windows\CurrentVersion\Uninstall\{8C1F4E52-7B0A-4E2B-9B5D-2F6A1D9C4E71}_is1', $true)
        if (-not $key) { return }
        try {
            if (([string]$key.GetValue('InstallLocation')).TrimEnd('\') -eq $dir) {
                $key.SetValue('DisplayVersion', $version)
            }
        } finally {
            $key.Close()
        }
    }

    # An expected refusal: the message alone, without PowerShell's error report.
    # As a saved file the exit code says that it failed.
    function Deny([string]$message) {
        Write-Host $message -ForegroundColor Red
        if ($fromFile) { exit 1 }
    }

    # mahcode.exe processes that run the file we are about to replace.
    function Assert-NotRunning([string]$exe) {
        $running = @(Get-Process -Name mahcode -ErrorAction SilentlyContinue |
            Where-Object { -not $_.Path -or $_.Path -eq $exe })
        if ($running.Count -eq 0) { return }
        $ids = ($running | ForEach-Object { $_.Id }) -join ', '
        throw ("mahcode is running (process $ids), so nothing was changed. Stop it: use 'Stop mahcode' in " +
            "the Start menu if you have it, press Ctrl+C in the window that runs 'mahcode serve', or run 'Stop-Process -Id $ids' (this interrupts running " +
            "chats). Then run the installer again.")
    }

    function ConvertTo-PathEntry([string]$entry) {
        [System.Environment]::ExpandEnvironmentVariables($entry.Trim().Trim('"')).TrimEnd('\')
    }

    # Append $dir to the user's PATH, once. The value is read unexpanded and
    # written back with its own registry type; `setx` would truncate it.
    function Add-ToUserPath([string]$dir) {
        $key = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey('Environment')
        try {
            $options = [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames
            $value = [string]$key.GetValue('Path', '', $options)
            $kind = [Microsoft.Win32.RegistryValueKind]::ExpandString
            if ($key.GetValueNames() -contains 'Path') { $kind = $key.GetValueKind('Path') }
            $wanted = ConvertTo-PathEntry $dir
            foreach ($entry in $value.Split(';')) {
                if ($entry -and (ConvertTo-PathEntry $entry) -eq $wanted) { return $false }
            }
            $new = $dir
            if ($value) { $new = $value.TrimEnd(';') + ';' + $dir }
            if ($new.Length -ge 32767) {
                Write-Warning "Your PATH is full, so $dir was not added to it."
                return $false
            }
            $key.SetValue('Path', $new, $kind)
        } finally {
            $key.Close()
        }
        # Setting any user variable this way tells Explorer to reload the
        # environment, so that new terminals see the new PATH.
        [System.Environment]::SetEnvironmentVariable('MAHCODE_PATH_CHANGED', '1', 'User')
        [System.Environment]::SetEnvironmentVariable('MAHCODE_PATH_CHANGED', $null, 'User')
        return $true
    }

    if ([System.Environment]::OSVersion.Platform -ne 'Win32NT') {
        throw 'This installer is for Windows. On Linux and macOS use scripts/install.sh.'
    }
    $arch = $env:PROCESSOR_ARCHITEW6432
    if (-not $arch) { $arch = $env:PROCESSOR_ARCHITECTURE }
    if ($arch -ne 'AMD64') { throw "Unsupported architecture '$arch' (only 64-bit x86 Windows is supported)." }
    # Windows PowerShell 5.1 may not offer TLS 1.2 by itself.
    [System.Net.ServicePointManager]::SecurityProtocol =
        [System.Net.ServicePointManager]::SecurityProtocol -bor [System.Net.SecurityProtocolType]::Tls12

    $dir = $env:MAHCODE_INSTALL_DIR
    if (-not $dir) {
        if (-not $env:LOCALAPPDATA) { throw 'LOCALAPPDATA is not set; set MAHCODE_INSTALL_DIR.' }
        $dir = Join-Path $env:LOCALAPPDATA 'Programs\mahcode'
    }
    $dir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($dir)
    $dir = [System.IO.Path]::GetFullPath($dir).TrimEnd('\')
    if ($dir.Contains(';')) { throw "The install folder must not contain ';': $dir" }
    $exe = Join-Path $dir 'mahcode.exe'
    $installed = Get-InstalledVersion $exe

    $work = Join-Path ([System.IO.Path]::GetTempPath()) ('mahcode-install-' + [System.Guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $work | Out-Null
    try {
        $base = $env:MAHCODE_RELEASES_URL
        if ($base) { $base = $base.TrimEnd('/') }
        $downloadRoot = "https://github.com/$repo/releases/download"
        if ($base) { $downloadRoot = "$base/download" }
        $releasesPage = "https://github.com/$repo/releases"

        if ($env:MAHCODE_VERSION) {
            $version = $env:MAHCODE_VERSION -replace '^v', ''
            $tag = "v$version"
            $asset = "mahcode-$version-$target.zip"
            $expected = Get-ListedSha "$downloadRoot/$tag" $asset $work
            if (-not $expected) {
                Deny ("Release $tag has no Windows download. Nothing was changed. See $releasesPage, or remove " +
                    "`$env:MAHCODE_VERSION to get the newest release that has one.")
                return
            }
            if ($installed -and $version -match '^\d+\.\d+\.\d+$' -and $installed -gt [version]$version) {
                Write-Host "==> Replacing mahcode $installed with the older $version, as MAHCODE_VERSION asks"
            }
        } else {
            $list = "https://api.github.com/repos/$repo/releases?per_page=100"
            if ($base) { $list = "$base/releases" }
            Save-Url $list (Join-Path $work 'releases.json')
            # Assigned first: Windows PowerShell 5.1 passes a JSON array down a
            # pipeline as one object.
            $releases = Get-Content -Raw -LiteralPath (Join-Path $work 'releases.json') | ConvertFrom-Json
            $stable = @($releases |
                Where-Object { -not $_.draft -and -not $_.prerelease -and $_.tag_name -match '^v\d+\.\d+\.\d+$' } |
                Sort-Object { [version]($_.tag_name.Substring(1)) } -Descending)
            $expected = $null
            foreach ($release in $stable) {
                $tag = $release.tag_name
                $version = $tag.Substring(1)
                $asset = "mahcode-$version-$target.zip"
                $names = @($release.assets | ForEach-Object { $_.name })
                if ($names -notcontains $asset -or $names -notcontains 'SHA256SUMS') { continue }
                # The zip is uploaded just before SHA256SUMS lists it.
                $expected = Get-ListedSha "$downloadRoot/$tag" $asset $work
                if ($expected) { break }
            }
            if (-not $expected) {
                Deny "No mahcode release has a Windows download yet. Nothing was changed. See $releasesPage."
                return
            }
            $newest = $stable[0].tag_name.Substring(1)
            $missing = ''
            if ($newest -ne $version) { $missing = "The newer release $newest has no Windows download (yet)." }
            if ($installed -and $installed -gt [version]$version) {
                Write-Host ("mahcode $installed is installed, which is newer than $version, the newest release with a " +
                    "Windows download. $missing Nothing was changed. To go back to $version anyway, set " +
                    "`$env:MAHCODE_VERSION = '$version' and run the installer again.")
                return
            }
            if ($missing) { Write-Host "==> $missing Installing $version, the newest one that has it." }
        }
        Assert-NotRunning $exe
        $downloads = "$downloadRoot/$tag"

        Write-Host "==> Downloading $asset ($tag)"
        $zip = Join-Path $work $asset
        Save-Url "$downloads/$asset" $zip
        $actual = Get-Sha256 $zip
        if ($actual -ne $expected) {
            throw "Checksum mismatch for $asset (expected $expected, got $actual). Nothing was changed."
        }
        Write-Host "==> Checksum verified ($actual)"

        Add-Type -AssemblyName System.IO.Compression.FileSystem
        [System.IO.Compression.ZipFile]::ExtractToDirectory($zip, (Join-Path $work 'unpacked'))
        $new = Join-Path $work "unpacked\mahcode-$version-$target\mahcode.exe"
        if (-not (Test-Path -LiteralPath $new)) { throw "mahcode.exe not found in $asset" }
        $reported = & $new --version
        if ($LASTEXITCODE -ne 0) {
            throw "The downloaded program does not run on this system (exit code $LASTEXITCODE). Nothing was changed."
        }

        # Copy next to the target and swap, so the program is replaced whole.
        New-Item -ItemType Directory -Force -Path $dir | Out-Null
        $staged = "$exe.new"
        Copy-Item -LiteralPath $new -Destination $staged -Force
        try {
            Assert-NotRunning $exe
            if (Test-Path -LiteralPath $exe) {
                [System.IO.File]::Replace($staged, $exe, [System.Management.Automation.Language.NullString]::Value)
            } else {
                [System.IO.File]::Move($staged, $exe)
            }
        } finally {
            if (Test-Path -LiteralPath $staged) { Remove-Item -LiteralPath $staged -Force }
        }
        Write-Host "==> Installed $reported to $exe"
        Update-SetupEntry $dir $version
    } finally {
        Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
    }

    if (Add-ToUserPath $dir) {
        Write-Host "==> Added $dir to your PATH (terminals that are already open do not see it)"
    }
    if (($env:Path -split ';') -notcontains $dir) { $env:Path = "$($env:Path.TrimEnd(';'));$dir" }

    $found = Get-Command mahcode -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($found -and $found.Source -ne $exe) {
        Write-Warning "Another mahcode comes first on your PATH: $($found.Source)"
    }

    Write-Host ''
    if (Test-Path -LiteralPath (Join-Path $dir 'mahcode-launcher.exe')) {
        Write-Host "Start mahcode from the Start menu ('mahcode'); stop it with 'Stop mahcode'."
        return
    }
    Write-Host 'Start mahcode (keep that window open; Ctrl+C stops it):'
    Write-Host '  mahcode serve'
    Write-Host 'Then open http://127.0.0.1:4040 in your browser.'
    Write-Host ''
    Write-Host 'mahcode does not start by itself yet: run "mahcode serve" again after signing in.'
    Write-Host 'To upgrade, stop mahcode and run this installer again.'
    Write-Host "Uninstall and known limits: https://github.com/$repo/blob/main/docs/guides/installation.md#windows"
} ([bool]$MyInvocation.MyCommand.Path)
