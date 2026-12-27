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

function Write-Release([string]$name, [string]$sha) {
    $files = New-Item -ItemType Directory -Force (Join-Path $work "site\$name\download\v$version")
    Copy-Item $zipFile $files
    "{`"tag_name`": `"v$version`"}" | Set-Content -Encoding ascii (Join-Path $work "site\$name\latest")
    "$sha  $($zipFile.Name)" | Set-Content -Encoding ascii (Join-Path $files 'SHA256SUMS')
}

$good = (Get-FileHash -Algorithm SHA256 $zipFile).Hash.ToLowerInvariant()
Write-Release 'good' $good
Write-Release 'bad' ('0' * 64)
Write-Release 'other' $good
"$good  mahcode-$version-x86_64-unknown-linux-gnu.tar.gz" |
    Set-Content -Encoding ascii (Join-Path $work "site\other\download\v$version\SHA256SUMS")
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

# The way a user runs it: irm | iex. Returns the error message, if any.
function Install([string]$release, [string]$dir, [string]$wanted) {
    $env:MAHCODE_RELEASES_URL = "$web/$release"
    $env:MAHCODE_INSTALL_DIR = $dir
    $env:MAHCODE_VERSION = $wanted
    try {
        Invoke-RestMethod "$web/install.ps1" | Invoke-Expression | Out-Host
        return ''
    } catch {
        Write-Host "installer stopped: $($_.Exception.Message)"
        return $_.Exception.Message
    }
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
    Assert ((Install 'other' '' '') -match 'no Windows download') 'a release without a Windows file is explained'

    Assert ((Install 'good' '' '') -eq '') 'fresh install'
    Assert (Test-Path $exe) 'mahcode.exe is in the default folder'
    Assert ((& $exe --version) -match [regex]::Escape($version)) 'the installed program reports the version'
    $path = Get-UserPath
    Assert ($path.Value -ceq "$long;$dir") 'the folder is appended and the long PATH is otherwise unchanged'
    Assert ($path.Kind -eq 'ExpandString') 'PATH keeps its registry type'

    Assert ((Install 'good' '' "v$version") -eq '') 'second run (upgrade), version with v'
    Assert ((Get-UserPath).Value -ceq "$long;$dir") 'the second run does not add the folder again'
    Assert (@(Get-ChildItem $dir).Count -eq 1) 'no leftover files'

    $hash = (Get-FileHash $exe).Hash
    Assert ((Install 'bad' '' $version) -match 'Checksum mismatch') 'a wrong checksum is refused on upgrade'
    Assert ((Get-FileHash $exe).Hash -eq $hash) 'the installed program is unchanged'

    $spaces = Join-Path $work 'a folder with spaces\mahcode'
    Set-UserPath 'C:\plain' 'String'
    Assert ((Install 'good' "$spaces\" '') -eq '') 'install into a folder with spaces'
    Assert (Test-Path (Join-Path $spaces 'mahcode.exe')) 'mahcode.exe is in that folder'
    Assert ((Get-UserPath).Value -ceq "C:\plain;$spaces") 'that folder is on PATH'
    Assert ((Get-UserPath).Kind -eq 'String') 'a REG_SZ PATH stays REG_SZ'

    # As a saved file: a failure must give a non-zero exit code.
    $shell = (Get-Process -Id $PID).Path
    $env:MAHCODE_RELEASES_URL = "$web/bad"; $env:MAHCODE_INSTALL_DIR = $spaces; $env:MAHCODE_VERSION = ''
    $ErrorActionPreference = 'Continue'
    & $shell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot 'install.ps1') 2>&1 | Out-Host
    $code = $LASTEXITCODE
    $ErrorActionPreference = 'Stop'
    Assert ($code -ne 0) 'run as a file, a failure has a non-zero exit code'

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
