# Test install.ps1 against a local copy of a release, then the installed
# program. Changes the user's PATH and installs into %LOCALAPPDATA%, so it is
# only for a throwaway CI runner (.github/workflows/windows-installer.yml).
param([Parameter(Mandatory = $true)][string]$Zip)

$ErrorActionPreference = 'Stop'
if (-not $env:CI) { throw 'This test changes the user profile; it only runs in CI.' }
Write-Output "PowerShell $($PSVersionTable.PSVersion)"

$root = Split-Path -Parent $PSScriptRoot
$zipFile = Get-Item $Zip
$version = (Get-Content -Raw (Join-Path $root 'VERSION')).Trim()
$work = Join-Path $root ".tmp\install-test-$($PSVersionTable.PSVersion.Major)"
if (Test-Path $work) { Remove-Item -Recurse -Force $work }

function Assert([bool]$ok, [string]$what) {
    if (-not $ok) { throw "FAILED: $what" }
    Write-Output "ok: $what"
}

# A release as GitHub lists it. `win` says what of it exists for Windows:
# 'yes', 'no', or 'unlisted' (zip uploaded, SHA256SUMS not yet updated).
function New-Release([string]$v, [string]$win, [switch]$prerelease, [switch]$draft) {
    $assets = @(@{ name = 'SHA256SUMS' }, @{ name = "mahcode-$v-x86_64-unknown-linux-gnu.tar.gz" })
    if ($win -ne 'no') { $assets += @{ name = "mahcode-$v-x86_64-pc-windows-msvc.zip" } }
    @{ tag_name = "v$v"; draft = [bool]$draft; prerelease = [bool]$prerelease; assets = $assets; win = $win }
}

# A release source: the list, `latest` and each release's files. $sha is the
# checksum listed for Windows files.
function Write-Site([string]$name, [object[]]$releases, [string]$sha) {
    $site = New-Item -ItemType Directory -Force (Join-Path $work "site\$name")
    ConvertTo-Json -InputObject @($releases) -Depth 4 | Set-Content -Encoding ascii (Join-Path $site 'releases')
    ConvertTo-Json -InputObject $releases[0] -Depth 4 | Set-Content -Encoding ascii (Join-Path $site 'latest')
    foreach ($release in $releases) {
        $v = $release.tag_name.Substring(1)
        $files = New-Item -ItemType Directory -Force (Join-Path $site "download\v$v")
        $sums = @("$('a' * 64)  mahcode-$v-x86_64-unknown-linux-gnu.tar.gz")
        if ($release.win -eq 'yes') {
            $sums += "$sha  mahcode-$v-x86_64-pc-windows-msvc.zip"
            if ($v -eq $version) { Copy-Item $zipFile $files }
        }
        $sums | Set-Content -Encoding ascii (Join-Path $files 'SHA256SUMS')
    }
}

$good = (Get-FileHash -Algorithm SHA256 $zipFile).Hash.ToLowerInvariant()
$here = New-Release $version 'yes'
Write-Site 'good' @((New-Release '0.0.1' 'yes'), $here) $good
Write-Site 'bad' @($here) ('0' * 64)
# Nothing newer than this build is usable: not the unsorted newer releases
# without a Windows file, nor a prerelease or draft that has one.
Write-Site 'behind' @(
    (New-Release '999.0.0' 'no'), (New-Release '0.0.1' 'yes'),
    (New-Release '1000.0.0' 'yes' -prerelease), (New-Release '1001.0.0' 'yes' -draft),
    (New-Release '998.0.0' 'unlisted'), $here) $good
Write-Site 'none' @((New-Release '999.0.0' 'no'), (New-Release $version 'no')) $good
Write-Site 'older' @((New-Release '999.0.0' 'no'), (New-Release '0.0.1' 'yes')) $good
Write-Site 'newer' @((New-Release '999.0.0' 'yes')) $good
Copy-Item (Join-Path $PSScriptRoot 'install.ps1') (Join-Path $work 'site')

$web = 'http://127.0.0.1:8765'
$server = Start-Process python -PassThru -WindowStyle Hidden -ArgumentList `
    '-m', 'http.server', '8765', '--bind', '127.0.0.1', '--directory', "`"$work\site`""

function Get-UserPath {
    $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment')
    try {
        $value = $key.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
        return @{ Value = [string]$value; Kind = [string]$key.GetValueKind('Path') }
    } finally { $key.Close() }
}

function Set-UserPath([string]$value, [string]$kind) {
    $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true)
    try { $key.SetValue('Path', $value, [Microsoft.Win32.RegistryValueKind]$kind) } finally { $key.Close() }
}

# The way a user runs it: irm | iex. Returns everything it said.
function Install([string]$release, [string]$dir, [string]$wanted) {
    $env:MAHCODE_RELEASES_URL = "$web/$release"
    $env:MAHCODE_INSTALL_DIR = $dir
    $env:MAHCODE_VERSION = $wanted
    $said = try {
        Invoke-RestMethod "$web/install.ps1" | Invoke-Expression *>&1 | Out-String -Width 4096
    } catch {
        "installer stopped: $($_.Exception.Message)"
    }
    Write-Host $said
    return $said
}

# As a saved file. Returns what it said and its exit code.
function Install-AsFile([string]$release, [string]$dir, [string]$wanted) {
    $env:MAHCODE_RELEASES_URL = "$web/$release"
    $env:MAHCODE_INSTALL_DIR = $dir
    $env:MAHCODE_VERSION = $wanted
    $shell = (Get-Process -Id $PID).Path
    $ErrorActionPreference = 'Continue'
    $said = & $shell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot 'install.ps1') 2>&1 |
        Out-String -Width 4096
    $code = $LASTEXITCODE
    Write-Host $said
    return @{ Said = $said; Code = $code }
}

try {
    foreach ($try in 1..50) {
        try { Invoke-WebRequest "$web/install.ps1" -UseBasicParsing | Out-Null; break } catch { Start-Sleep -Milliseconds 200 }
    }

    # A long PATH with unexpanded variables, well past setx's 1024 characters.
    $long = '%USERPROFILE%\first;' + ((1..150 | ForEach-Object { "C:\padding\folder number $_" }) -join ';') + ';%SystemRoot%\last'
    Set-UserPath $long 'ExpandString'

    $dir = Join-Path $env:LOCALAPPDATA 'Programs\mahcode'
    $exe = Join-Path $dir 'mahcode.exe'
    if (Test-Path $dir) { Remove-Item -Recurse -Force $dir }

    Assert ((Install 'bad' '' '') -match 'Checksum mismatch') 'a wrong checksum is refused'
    Assert (-not (Test-Path $dir)) 'a refused fresh install creates nothing'
    Assert ((Get-UserPath).Value -ceq $long) 'a refused install leaves PATH alone'
    $none = 'No mahcode release has a Windows download yet'
    $said = Install 'none' '' ''
    Assert ($said -match $none -and $said -notmatch 'CategoryInfo|Exception|installer stopped') 'no release with Windows: one clean message'
    Assert ((Install 'none' '' $version) -match "Release v$version has no Windows download") 'a named version without a Windows file fails'
    $run = Install-AsFile 'none' '' ''
    Assert ($run.Code -ne 0 -and $run.Said -match $none) 'as a file, no Windows release is a failure'
    $run = Install-AsFile 'none' '' $version
    Assert ($run.Code -ne 0) 'as a file, a version without a Windows file is a failure'
    Assert (-not (Test-Path $dir)) 'none of these created anything'
    Assert (-not (Test-Path (Join-Path ([System.IO.Path]::GetTempPath()) 'mahcode-install-*'))) 'no temporary folder is left'

    $said = Install 'behind' '' ''
    Assert ($said -match "release 999\.0\.0 has no Windows download \(yet\)\. Installing $([regex]::Escape($version))") 'it says which older release it takes'
    Assert ((& $exe --version) -match [regex]::Escape($version)) 'and installs that one'
    # Windows may still hold a program for a moment after it ran.
    foreach ($try in 1..50) {
        try { Remove-Item -Recurse -Force $dir; break } catch { if ($try -eq 50) { throw }; Start-Sleep -Milliseconds 200 }
    }
    Set-UserPath $long 'ExpandString'

    Assert ((Install 'good' '' '') -match '==> Installed mahcode') 'fresh install'
    Assert (Test-Path $exe) 'mahcode.exe is in the default folder'
    Assert ((& $exe --version) -match [regex]::Escape($version)) 'the installed program reports the version'
    $path = Get-UserPath
    Assert ($path.Value -ceq "$long;$dir") 'the folder is appended and the long PATH is otherwise unchanged'
    Assert ($path.Kind -eq 'ExpandString') 'PATH keeps its registry type'

    $said = Install 'good' '' "v$version"
    Assert ($said -match '==> Installed mahcode') 'second run (upgrade), version with v'
    Assert ((Get-UserPath).Value -ceq "$long;$dir") 'the second run does not add the folder again'
    Assert (@(Get-ChildItem $dir).Count -eq 1) 'no leftover files'

    $hash = (Get-FileHash $exe).Hash
    Assert ((Install 'bad' '' $version) -match 'Checksum mismatch') 'a wrong checksum is refused on upgrade'
    Assert ((Get-FileHash $exe).Hash -eq $hash) 'the installed program is unchanged'

    Set-UserPath 'C:\untouched' 'String'
    $written = (Get-Item $exe).LastWriteTimeUtc
    $run = Install-AsFile 'older' '' ''
    Assert ($run.Code -eq 0 -and $run.Said -match 'is installed, which is newer than 0\.0\.1' -and
        $run.Said -match '999\.0\.0 has no Windows download' -and $run.Said -match 'Nothing was changed') 'it does not downgrade, and says so'
    Assert ((Install 'older' '' '') -match 'Nothing was changed') 'nor through irm | iex'
    Assert ((Get-FileHash $exe).Hash -eq $hash -and (Get-Item $exe).LastWriteTimeUtc -eq $written) 'the program was not touched'
    Assert ((Get-UserPath).Value -ceq 'C:\untouched') 'nor was PATH'

    # `update --check` against a newer release with and without a Windows file.
    $env:MAHCODE_RELEASES_URL = "$web/none"
    $said = (& $exe update --check | Out-String)
    Write-Output $said
    Assert ($said -match '999\.0\.0 is out, but has no Windows download yet') 'update --check does not announce it'
    $env:MAHCODE_RELEASES_URL = "$web/newer"
    $said = (& $exe update --check | Out-String)
    Write-Output $said
    Assert ($said -match '999\.0\.0 is available' -and $said -match 'install\.ps1') 'update --check announces one with a Windows file'

    $spaces = Join-Path $work 'a folder with spaces\mahcode'
    Set-UserPath 'C:\plain' 'String'
    $said = Install 'good' "$spaces\" ''
    Assert ($said -match '==> Installed mahcode') 'install into a folder with spaces'
    Assert (Test-Path (Join-Path $spaces 'mahcode.exe')) 'mahcode.exe is in that folder'
    Assert ((Get-UserPath).Value -ceq "C:\plain;$spaces") 'that folder is on PATH'
    Assert ((Get-UserPath).Kind -eq 'String') 'a REG_SZ PATH stays REG_SZ'

    Assert ((Install-AsFile 'bad' $spaces '').Code -ne 0) 'run as a file, a failure has a non-zero exit code'

    $ErrorActionPreference = 'Continue'
    $said = (& $exe update --yes 2>&1 | Out-String)
    $code = $LASTEXITCODE
    $ErrorActionPreference = 'Stop'
    Write-Output $said
    Assert ($code -ne 0 -and $said -match 'install\.ps1') 'mahcode update points to the installer'
    Assert ((Get-FileHash $exe).Hash -eq $hash -and @(Get-ChildItem $dir).Count -eq 1) 'mahcode update changed nothing'

    $env:MAHCODE_DATA_DIR = Join-Path $work 'data'
    $mahcode = Start-Process $exe -PassThru -WindowStyle Hidden -ArgumentList 'serve', '--port', '4567' `
        -RedirectStandardOutput (Join-Path $work 'serve.out') -RedirectStandardError (Join-Path $work 'serve.err')
    try {
        $health = $null
        foreach ($try in 1..150) {
            try { $health = Invoke-RestMethod 'http://127.0.0.1:4567/api/health'; break } catch { Start-Sleep -Milliseconds 200 }
        }
        Assert ($null -ne $health) "serve answers /api/health: $($health | ConvertTo-Json -Compress)"
        $page = (Invoke-WebRequest 'http://127.0.0.1:4567/' -UseBasicParsing).Content
        $script = [regex]::Match($page, 'src="(?:\./|/)?(assets/[^"]+\.js)"').Groups[1].Value
        Assert ($script -ne '') 'the web page is the built frontend'
        $asset = Invoke-WebRequest "http://127.0.0.1:4567/$script" -UseBasicParsing
        Assert ($asset.RawContentLength -gt 1000) "its script is served: $script"

        Assert ((Install 'good' $dir '') -match 'mahcode is running') 'an upgrade while running is refused'
        Assert (-not $mahcode.HasExited) 'the running mahcode was not stopped'
        Assert ((Get-FileHash $exe).Hash -eq $hash) 'the running program is unchanged'
    } finally {
        if (-not $mahcode.HasExited) { Stop-Process -Id $mahcode.Id -Force }
        Get-Content (Join-Path $work 'serve.out'), (Join-Path $work 'serve.err') -ErrorAction SilentlyContinue
    }
} finally {
    Stop-Process -Id $server.Id -Force -ErrorAction SilentlyContinue
}
Write-Output 'All installer checks passed.'
exit 0  # the failures provoked above must not become the step's exit code
