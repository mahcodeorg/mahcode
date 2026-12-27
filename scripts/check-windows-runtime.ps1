# Fail if a program would need a runtime that Windows does not ship.
param([Parameter(Mandatory = $true)][string]$Exe)

$ErrorActionPreference = 'Stop'
$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
$dumpbin = & $vswhere -latest -products '*' -find 'VC\Tools\MSVC\**\bin\Hostx64\x64\dumpbin.exe' |
    Select-Object -First 1
if (-not $dumpbin) { throw 'dumpbin.exe not found, cannot check the runtime dependencies' }
$needed = & $dumpbin /nologo /dependents $Exe | ForEach-Object { $_.Trim() } | Where-Object { $_ -match '\.dll$' }
Write-Output "DLLs used by $(Split-Path -Leaf $Exe): $($needed -join ', ')"
$extra = $needed | Where-Object { $_ -match '^(vcruntime|msvcp|msvcr|vcomp|concrt|ucrtbase|api-ms-win-crt)' }
if ($extra) { throw "$Exe needs a runtime that a fresh Windows may not have: $($extra -join ', ')" }
