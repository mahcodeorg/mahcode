# Test the Windows setup file, the Start menu entries and their upgrades to and
# from install.ps1. Changes the user profile, so it only runs on a throwaway CI
# runner (.github/workflows/windows-installer.yml).
param(
    [Parameter(Mandatory = $true)][string]$Setup,
    [Parameter(Mandatory = $true)][string]$Zip,
    [Parameter(Mandatory = $true)][string]$OlderSetup
)

$ErrorActionPreference = 'Stop'
if (-not $env:CI) { throw 'This test changes the user profile; it only runs in CI.' }

$root = Split-Path -Parent $PSScriptRoot
$setupFile = (Get-Item $Setup).FullName
$zipFile = Get-Item $Zip
$version = (Get-Content -Raw (Join-Path $root 'VERSION')).Trim()
$work = Join-Path $root '.tmp\setup-test'
if (Test-Path $work) { Remove-Item -Recurse -Force $work }
New-Item -ItemType Directory -Force $work | Out-Null

$dir = Join-Path $env:LOCALAPPDATA 'Programs\mahcode'
$programs = [Environment]::GetFolderPath('Programs')
$desktop = [Environment]::GetFolderPath('Desktop')
$startLink = Join-Path $programs 'mahcode.lnk'
$stopLink = Join-Path $programs 'Stop mahcode.lnk'
$entry = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{8C1F4E52-7B0A-4E2B-9B5D-2F6A1D9C4E71}_is1'
$url = 'http://127.0.0.1:4040'
$env:MAHCODE_DATA_DIR = Join-Path $work 'data'

function Assert([bool]$ok, [string]$what) {
    if (-not $ok) {
        Get-ChildItem (Join-Path $env:MAHCODE_DATA_DIR 'logs') -ErrorAction SilentlyContinue |
            ForEach-Object { Write-Output "--- $($_.Name)"; Get-Content $_.FullName -Tail 30 }
        throw "FAILED: $what"
    }
    Write-Host "ok: $what"
}

function Wait-For([scriptblock]$condition, [int]$seconds = 60) {
    foreach ($try in 1..($seconds * 5)) {
        if (& $condition) { return $true }
        Start-Sleep -Milliseconds 200
    }
    return $false
}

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

function Invoke-Setup([string]$log, [string[]]$more = @()) {
    $arguments = @('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', "/LOG=`"$work\$log.log`"") + $more
    $process = Start-Process $setupFile -Wait -PassThru -ArgumentList $arguments
    Write-Host "setup exit code $($process.ExitCode)"
    return $process.ExitCode
}

function Invoke-Uninstall([string]$folder) {
    $process = Start-Process (Join-Path $folder 'unins000.exe') -Wait -PassThru `
        -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART'
    Write-Host "uninstall exit code $($process.ExitCode)"
    return $process.ExitCode
}

function Invoke-Launcher([string]$folder, [string[]]$arguments) {
    $process = Start-Process (Join-Path $folder 'mahcode-launcher.exe') -PassThru -ArgumentList $arguments
    if (-not $process.WaitForExit(120000)) { throw "the launcher did not end: $arguments" }
    return $process.ExitCode
}

function Get-Server { @(Get-Process -Name mahcode -ErrorAction SilentlyContinue) }

function Test-Healthy {
    try { (Invoke-RestMethod "$url/api/health" -TimeoutSec 2).status -eq 'ok' } catch { $false }
}

Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes

# Click a button (a pattern) in a window of a process (a pattern) that says $text.
function Invoke-Button([string]$owner, [string]$text, [string]$button) {
    $any = [System.Windows.Automation.Condition]::TrueCondition
    $seen = @{}
    $clicked = Wait-For {
        $windows = [System.Windows.Automation.AutomationElement]::RootElement.FindAll('Children', $any)
        foreach ($window in $windows) {
            try {
                $process = (Get-Process -Id $window.Current.ProcessId -ErrorAction Stop).ProcessName
                if ($process -notmatch $owner) { continue }
                $parts = @($window.FindAll('Subtree', $any))
                $names = @($parts | ForEach-Object { $_.Current.Name })
                $seen[$window.Current.Name] = "$process : $($names -join ' | ')"
                if (-not ($names -match $text)) { continue }
                $found = $parts | Where-Object {
                    $_.Current.ControlType -eq [System.Windows.Automation.ControlType]::Button -and
                    ($_.Current.Name -replace '&', '') -match $button
                } | Select-Object -First 1
                if (-not $found) { continue }
                $found.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
                return $true
            } catch { continue }
        }
        return $false
    } 30
    if (-not $clicked) { $seen.Values | ForEach-Object { Write-Host "window: $_" } }
    Assert $clicked "a window says '$text'; clicked $button"
    Start-Sleep -Seconds 1
}

function Answer-Uninstaller([string]$text, [string]$button) {
    Invoke-Button '^(_iu|_unins|unins)' $text "^$button`$"
}

function Wait-UninstallerGone {
    Wait-For { -not (Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.ProcessName -match '^(_iu|_unins|unins)' }) } 30
}

function Get-MessageBox {
    Get-Process -Name mahcode-launcher -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowTitle -eq 'mahcode' }
}

# mahcode's own window is a launcher that stays until it is closed. Its title is
# the same as a message box's, so call this only where no message box can be.
function Close-Window {
    $windows = @(Get-MessageBox)
    foreach ($window in $windows) { $null = $window.CloseMainWindow() }
    Assert (Wait-For { @($windows | Where-Object { -not $_.HasExited }).Count -eq 0 } 20) 'the mahcode window closes'
}

# The process that shows mahcode's window, once there is one.
function Get-Window {
    Assert (Wait-For { @(Get-MessageBox).Count -eq 1 } 30) 'mahcode shows its window'
    return @(Get-MessageBox)[0]
}

# Start mahcode from $folder and leave its window open.
function Open-Window([string]$folder) {
    Start-Process (Join-Path $folder 'mahcode-launcher.exe') -ArgumentList '--quiet'
    Assert (Wait-For { Test-Healthy }) 'mahcode starts'
    return Get-Window
}

# End the server behind the window's back, so that only the window is left.
function Stop-ServerOnly {
    Get-Server | Stop-Process -Force
    Assert (Wait-For { @(Get-Process -Name mahcode-launcher -ErrorAction SilentlyContinue).Count -eq 1 }) 'only the window is left'
}

# A local release for install.ps1.
$files = New-Item -ItemType Directory -Force (Join-Path $work "site\download\v$version")
Copy-Item $zipFile $files
$sha = (Get-FileHash -Algorithm SHA256 $zipFile).Hash.ToLowerInvariant()
"$sha  $($zipFile.Name)" | Set-Content -Encoding ascii (Join-Path $files 'SHA256SUMS')
$list = @(@{ tag_name = "v$version"; draft = $false; prerelease = $false
        assets = @(@{ name = 'SHA256SUMS' }, @{ name = $zipFile.Name }) })
ConvertTo-Json -InputObject $list -Depth 4 | Set-Content -Encoding ascii (Join-Path $work 'site\releases')
$server = Start-Process python -PassThru -WindowStyle Hidden -ArgumentList `
    '-m', 'http.server', '8765', '--bind', '127.0.0.1', '--directory', "`"$work\site`""

function Install-Script([string]$folder) {
    $env:MAHCODE_RELEASES_URL = 'http://127.0.0.1:8765'
    $env:MAHCODE_INSTALL_DIR = $folder
    $env:MAHCODE_VERSION = ''
    $said = try {
        Get-Content -Raw (Join-Path $PSScriptRoot 'install.ps1') | Invoke-Expression *>&1 | Out-String -Width 4096
    } catch { "installer stopped: $($_.Exception.Message)" }
    $env:MAHCODE_RELEASES_URL = ''
    $env:MAHCODE_INSTALL_DIR = ''
    Write-Host $said
    return $said
}

try {
    Assert (Wait-For { try { Invoke-WebRequest 'http://127.0.0.1:8765/releases' -UseBasicParsing | Out-Null; $true } catch { $false } }) 'local release is served'

    $long = '%USERPROFILE%\first;' + ((1..150 | ForEach-Object { "C:\padding\folder number $_" }) -join ';')
    Set-UserPath $long 'ExpandString'

    # From install.ps1 to the setup file.
    Assert ((Install-Script $dir) -match '==> Installed mahcode') 'installed with install.ps1'
    Assert ((Invoke-Setup 'over-script') -eq 0) 'silent setup over an install.ps1 installation'
    Assert (Test-Path (Join-Path $dir 'mahcode-launcher.exe')) 'the launcher is in the same folder'
    Assert ((Get-UserPath).Value -ceq "$long;$dir") 'PATH has the folder once and is otherwise unchanged'
    Assert ((Get-UserPath).Kind -eq 'ExpandString') 'PATH keeps its registry type'
    Assert ((Get-ItemProperty $entry).DisplayVersion -eq $version) 'listed under Settings > Apps'
    Assert ((Get-ItemProperty $entry).DisplayName -eq 'mahcode') 'with the name mahcode'
    $shell = New-Object -ComObject WScript.Shell
    Assert ($shell.CreateShortcut($startLink).TargetPath -eq (Join-Path $dir 'mahcode-launcher.exe')) 'Start menu entry mahcode'
    Assert ($shell.CreateShortcut($stopLink).Arguments -eq '--stop') 'Start menu entry Stop mahcode'
    Assert (-not (Test-Path (Join-Path $desktop 'mahcode.lnk'))) 'no desktop icon by default'
    Assert ((Get-Server).Count -eq 0) 'a silent install starts nothing'

    # Two quick clicks on the Start menu entry.
    Start-Process $startLink
    Start-Process $startLink
    Assert (Wait-For { Test-Healthy }) 'the Start menu entry starts mahcode'
    Start-Sleep -Seconds 5
    $running = Get-Server
    Assert ($running.Count -eq 1) 'two quick clicks start one server'
    Assert ($running[0].Path -eq (Join-Path $dir 'mahcode.exe')) 'it is the installed one'
    Assert ($running[0].MainWindowHandle -eq 0) 'the server has no window'
    Assert (Wait-For { @(Get-MessageBox).Count -eq 1 } 30) 'mahcode opens one window of its own'
    Assert (-not ((Get-Content -Raw (Join-Path $env:MAHCODE_DATA_DIR 'logs\launcher.log')) -match 'WebView2 window unavailable')) 'with WebView2'
    $page = (Invoke-WebRequest "$url/" -UseBasicParsing).Content
    Assert ($page -match 'assets/[^"]+\.js') 'the web page is served'
    $log = Join-Path $env:MAHCODE_DATA_DIR 'logs\server.log'
    Assert (Wait-For { (Get-Content -Raw $log) -match 'mahcode server listening' } 10) 'the server output is in the log'

    # The window and the server do not depend on each other.
    Close-Window
    Start-Sleep -Seconds 2
    Assert ((Get-Server).Count -eq 1 -and (Test-Healthy)) 'closing the window leaves the server running'

    $first = $running[0].Id
    Start-Process $startLink
    $window = Get-Window
    Assert ((Get-Server).Count -eq 1 -and (Get-Server)[0].Id -eq $first) 'a later click opens the window on the same server'

    # Running: nothing is changed without being asked.
    $written = (Get-Item (Join-Path $dir 'mahcode.exe')).LastWriteTimeUtc
    Assert ((Invoke-Setup 'while-running') -ne 0) 'silent setup fails while mahcode runs'
    Assert ((Install-Script $dir) -match 'mahcode is running') 'install.ps1 refuses too'
    Assert ((Invoke-Uninstall $dir) -ne 0) 'silent uninstall fails while mahcode runs'
    Assert ((Test-Path (Join-Path $dir 'mahcode.exe')) -and (Test-Path $startLink)) 'nothing was removed'
    Assert ((Get-Server)[0].Id -eq $first -and (Test-Healthy)) 'the server kept running'
    Assert ((Get-Item (Join-Path $dir 'mahcode.exe')).LastWriteTimeUtc -eq $written) 'the program is unchanged'
    Assert (-not $window.HasExited) 'the window stays open'

    # As a user removes it: nothing happens to mahcode before a Yes.
    $uninstaller = Join-Path $dir 'unins000.exe'
    Start-Process $uninstaller
    Start-Sleep -Seconds 3
    Assert ((Get-Server).Count -eq 1 -and (Test-Healthy)) 'mahcode runs while the uninstaller asks'
    Answer-Uninstaller 'Are you sure' 'No'
    Assert (Wait-UninstallerGone) 'the uninstaller ends'
    Assert ((Get-Server)[0].Id -eq $first -and (Test-Healthy)) 'No leaves the server running'
    Start-Process $uninstaller
    Answer-Uninstaller 'Are you sure' 'Yes'
    Answer-Uninstaller 'Running chats are interrupted' 'No'
    Answer-Uninstaller 'nothing was changed' 'OK'
    Assert (Wait-UninstallerGone) 'the uninstaller ends'
    Assert ((Get-Server)[0].Id -eq $first -and (Test-Healthy)) 'declining the stop leaves the server running'
    Assert ((Test-Path (Join-Path $dir 'mahcode.exe')) -and (Test-Path $startLink)) 'and everything installed'
    Assert (-not $window.HasExited) 'the window too'

    # An upgrade by hand, with the server and the window left open.
    $windowState = Join-Path $env:MAHCODE_DATA_DIR 'window-state.json'
    Remove-Item $windowState -ErrorAction SilentlyContinue
    Start-Process $setupFile
    $wizard = '^' + [regex]::Escape("mahcode-$version")
    Invoke-Button $wizard 'additional tasks|Additional Tasks' '^Next'
    Invoke-Button $wizard 'Ready to Install' '^Install$'
    Invoke-Button $wizard 'Running chats are interrupted' '^Yes$'
    Assert (Wait-For { $window.HasExited }) 'setup closes the window'
    Assert (Test-Path $windowState) 'which saves its size'
    # The last page starts mahcode again.
    Invoke-Button $wizard 'Completing' '^Finish$'
    Assert (Wait-For { -not (Get-Process | Where-Object { $_.ProcessName -match $wizard }) } 30) 'the setup ends'
    Assert (Wait-For { Test-Healthy }) 'the upgraded mahcode runs'
    Assert ((Get-Server)[0].Id -ne $first) 'as a new server'
    $window = Get-Window

    # Stop through its Start menu entry. A killed server leaves its PID file.
    $pidFile = Join-Path $env:MAHCODE_DATA_DIR 'mahcode-daemon.pid'
    Assert (Test-Path $pidFile) 'the server has a PID file'
    # A window of the user's own, next to mahcode's.
    Start-Process msedge -ArgumentList '--new-window', 'about:blank'
    Start-Sleep -Seconds 5
    $edge = @(Get-CimInstance Win32_Process -Filter "Name='msedge.exe'" |
        Where-Object { $_.CommandLine -notmatch '--type=' } | ForEach-Object { $_.ProcessId })
    # Edge also starts short-lived processes of its own; only those that stay
    # count as the user's window.
    Start-Sleep -Seconds 10
    $edge = @($edge | Where-Object { Get-Process -Id $_ -ErrorAction SilentlyContinue })
    Assert ($edge.Count -gt 0) 'Edge is open'
    Start-Process $stopLink
    Assert (Wait-For { (Get-Server).Count -eq 0 }) 'Stop mahcode ends the server'
    Assert (-not (Test-Path $pidFile)) 'it shut down cleanly (removed its PID file)'
    Assert (@($edge | Where-Object { -not (Get-Process -Id $_ -ErrorAction SilentlyContinue) }).Count -eq 0) 'stopping leaves Edge open'
    Assert (Wait-For { $window.HasExited }) 'and closes the mahcode window'
    Assert (Wait-For { Get-MessageBox } 15) 'and says so in a message box'
    Get-MessageBox | Stop-Process
    Assert (Wait-For { -not (Get-Process -Name mahcode-launcher -ErrorAction SilentlyContinue) } 10) 'no launcher is left'
    Assert ((Invoke-Launcher $dir '--stop', '--quiet') -eq 0) 'stopping when nothing runs is fine'

    # Only a window is open: a silent setup closes it.
    $window = Open-Window $dir
    Stop-ServerOnly
    Assert ((Invoke-Setup 'window-only') -eq 0) 'silent setup with only the window open'
    Assert ($window.HasExited) 'it closed the window'

    # From the setup file back to install.ps1.
    Set-ItemProperty $entry DisplayVersion '0.0.1'
    Assert ((Install-Script $dir) -match '==> Installed mahcode') 'install.ps1 over a setup installation'
    Assert ((Get-ItemProperty $entry).DisplayVersion -eq $version) 'it updates the version under Settings > Apps'
    Assert ((Test-Path (Join-Path $dir 'mahcode-launcher.exe')) -and (Test-Path $startLink)) 'the Start menu entry stays'
    Assert ((Get-UserPath).Value -ceq "$long;$dir") 'PATH is unchanged'
    Assert ((Invoke-Setup 'again') -eq 0) 'the setup file upgrades it again'

    # An older setup over a newer mahcode.
    $exe = Join-Path $dir 'mahcode.exe'
    $written = (Get-Item $exe).LastWriteTimeUtc
    $older = (Get-Item $OlderSetup).FullName
    $process = Start-Process $older -Wait -PassThru -ArgumentList `
        '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', "/LOG=`"$work\older.log`""
    Assert ($process.ExitCode -ne 0) 'a silent older setup is refused'
    Assert ((Get-Content -Raw "$work\older.log") -match "mahcode $version is installed, which is newer than 0\.0\.1") 'naming both versions'
    Assert ((Get-Item $exe).LastWriteTimeUtc -eq $written -and (Get-ItemProperty $entry).DisplayVersion -eq $version) 'nothing was changed'

    # Its windows, asked: the pages, the question, then leaving the wizard.
    Start-Process $older
    $wizard = '^mahcode-0\.0\.1'
    Invoke-Button $wizard 'additional tasks|Additional Tasks' '^Next'
    Invoke-Button $wizard 'Ready to Install' '^Install$'
    Invoke-Button $wizard "mahcode $version is installed, which is newer than 0\.0\.1" '^No$'
    Invoke-Button $wizard 'nothing was changed' '^Cancel$'
    Assert (Wait-For { -not (Get-Process | Where-Object { $_.ProcessName -match $wizard }) } 30) 'the older setup ends'
    Assert ((Get-Item $exe).LastWriteTimeUtc -eq $written -and (Get-ItemProperty $entry).DisplayVersion -eq $version) 'No keeps the newer version'

    $process = Start-Process $older -Wait -PassThru -ArgumentList `
        '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/ALLOWDOWNGRADE'
    Assert ($process.ExitCode -eq 0 -and (Get-ItemProperty $entry).DisplayVersion -eq '0.0.1') '/ALLOWDOWNGRADE installs it'
    Assert ((Invoke-Setup 'back') -eq 0 -and (Get-ItemProperty $entry).DisplayVersion -eq $version) 'and the current setup upgrades it'

    # A server that the terminal interface started (in a console of its own).
    $terminal = Start-Process $exe -PassThru -WorkingDirectory $work
    Assert (Wait-For { Test-Healthy }) 'the terminal interface starts a server'
    $daemon = @(Get-Server | Where-Object { $_.Id -ne $terminal.Id })
    Assert ($daemon.Count -eq 1 -and -not $terminal.HasExited) 'as a second process'
    Assert ($daemon[0].MainWindowHandle -eq 0) 'without a window'
    Assert ((Invoke-Launcher $dir '--stop', '--quiet') -eq 0) 'Stop mahcode accepts it'
    Assert (Wait-For { -not (Get-Process -Id $daemon[0].Id -ErrorAction SilentlyContinue) }) 'the server ends'
    Assert (-not (Test-Path $pidFile)) 'cleanly'
    Stop-Process -Id $terminal.Id -Force -ErrorAction SilentlyContinue
    Wait-Process -Id $terminal.Id -ErrorAction SilentlyContinue

    # Its server stays when the terminal interface goes away.
    $terminal = Start-Process $exe -PassThru -WorkingDirectory $work
    Assert (Wait-For { Test-Healthy }) 'the terminal interface starts a server again'
    Stop-Process -Id $terminal.Id -Force
    Start-Sleep -Seconds 3
    Assert ((Get-Server).Count -eq 1 -and (Test-Healthy)) 'the server outlives its terminal'
    Assert ((Invoke-Setup 'over-terminal-server') -ne 0) 'a silent upgrade refuses while it runs'
    Assert ((Invoke-Launcher $dir '--stop', '--quiet') -eq 0) 'and can be stopped'
    Assert ((Get-Server).Count -eq 0 -and -not (Test-Path $pidFile)) 'cleanly, again'

    # Something else on the port.
    $other = Start-Process python -PassThru -WindowStyle Hidden -ArgumentList `
        '-m', 'http.server', '4040', '--bind', '127.0.0.1', '--directory', "`"$work\site`""
    try {
        Assert (Wait-For { try { Invoke-WebRequest "$url/releases" -UseBasicParsing | Out-Null; $true } catch { $false } }) 'port 4040 is taken'
        Assert ((Invoke-Launcher $dir '--quiet') -ne 0) 'start fails when the port is taken'
        Assert ((Get-Content -Raw (Join-Path $env:MAHCODE_DATA_DIR 'logs\launcher.log')) -match 'already used by another program') 'the reason is logged'
        Start-Process $startLink
        Assert (Wait-For { Get-MessageBox } 20) 'and shown in a message box'
        Get-MessageBox | Stop-Process
        Assert ((Get-Server).Count -eq 0) 'no server was started'
    } finally {
        Stop-Process -Id $other.Id -Force
    }

    # Uninstall keeps the data. The server runs, and Yes is answered.
    Assert (Test-Path (Join-Path $env:MAHCODE_DATA_DIR 'mahcode.db')) 'there is data'
    $window = Open-Window $dir
    Start-Process (Join-Path $dir 'unins000.exe')
    Answer-Uninstaller 'Are you sure' 'Yes'
    Answer-Uninstaller 'Running chats are interrupted' 'Yes'
    Answer-Uninstaller 'were kept' 'OK'
    Assert ($window.HasExited) 'the window was closed'
    Answer-Uninstaller 'successfully removed' 'OK'
    Assert (Wait-UninstallerGone) 'the uninstaller ends'
    Assert ((Get-Server).Count -eq 0 -and -not (Test-Path (Join-Path $env:MAHCODE_DATA_DIR 'mahcode-daemon.pid'))) 'the server was stopped cleanly'
    Assert (Wait-For { -not (Test-Path (Join-Path $dir 'mahcode.exe')) } 30) 'the program is removed'
    Assert (Wait-For { -not (Test-Path $dir) } 30) 'the empty program folder is removed'
    Assert (Wait-For { -not (Test-Path $entry) } 30) 'the Settings > Apps entry is removed'
    Assert (-not (Test-Path $startLink) -and -not (Test-Path $stopLink)) 'the shortcuts are removed'
    Assert ((Get-UserPath).Value -ceq $long) 'only our PATH entry is removed'
    Assert (Test-Path (Join-Path $env:MAHCODE_DATA_DIR 'mahcode.db')) 'the data is kept'

    # A user folder with spaces and non-English letters.
    $name = "J$([char]0x00FC)rgen $([char]0x0418)$([char]0x0432)$([char]0x0430)$([char]0x043D)"
    $home2 = New-Item -ItemType Directory -Force (Join-Path $work $name)
    $odd = Join-Path $home2 'Programs\mahcode'
    $env:MAHCODE_DATA_DIR = Join-Path $home2 'mahcode data'
    Assert ((Invoke-Setup 'odd' "/DIR=`"$odd`"", '/TASKS=desktopicon') -eq 0) "setup into $odd"
    Assert ((Get-UserPath).Value -ceq "$long;$odd") 'that folder is on PATH'
    Assert (Test-Path (Join-Path $desktop 'mahcode.lnk')) 'the desktop icon when asked for'
    # Only for the server: Windows derives the desktop and Start menu folders
    # that the setup writes to from this variable.
    $realProfile = $env:USERPROFILE
    $env:USERPROFILE = $home2.FullName
    $window = Open-Window $odd
    Assert ((Get-Server)[0].Path -eq (Join-Path $odd 'mahcode.exe')) 'the server runs from that folder'
    Assert ((Invoke-Launcher $odd '--stop', '--quiet') -eq 0) 'it stops'
    Assert ((Get-Server).Count -eq 0 -and -not (Test-Path (Join-Path $env:MAHCODE_DATA_DIR 'mahcode-daemon.pid'))) 'cleanly'
    Assert ($window.HasExited) 'and the window is closed'
    $window = Open-Window $odd
    Stop-ServerOnly
    $env:USERPROFILE = $realProfile
    Set-Content (Join-Path $odd 'my notes.txt') 'not ours'
    Assert ((Invoke-Uninstall $odd) -eq 0) 'uninstall with only the window open'
    Assert ($window.HasExited) 'it closed the window'
    Assert (Wait-For { -not (Test-Path (Join-Path $odd 'mahcode.exe')) } 30) 'the program is removed from there'
    Assert (Wait-For { -not (Test-Path (Join-Path $odd 'unins000.exe')) } 30) 'and the uninstaller'
    Assert ((Get-ChildItem -Force $odd).Name -eq 'my notes.txt') 'a file that is not ours stays, with its folder'
    Assert (Wait-For { (Get-UserPath).Value -ceq $long } 30) 'and from PATH'
    Assert (-not (Test-Path (Join-Path $desktop 'mahcode.lnk'))) 'and the desktop icon'
    Assert (Test-Path (Join-Path $env:MAHCODE_DATA_DIR 'mahcode.db')) 'its data is kept'
} finally {
    Get-Process -Name mahcode, mahcode-launcher, msedge -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    Stop-Process -Id $server.Id -Force -ErrorAction SilentlyContinue
}
Write-Output 'All setup checks passed.'
exit 0  # the failures provoked above must not become the step's exit code
