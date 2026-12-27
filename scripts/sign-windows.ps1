# The one place where Windows files get signed. Nothing is signed yet, so this
# does nothing. With a certificate, run `signtool sign /fd SHA256 /tr <timestamp
# server> /td SHA256 ... $Paths` here; the build scripts already call it for
# mahcode.exe, mahcode-launcher.exe and the setup file. (The uninstaller inside
# the setup also needs Inno Setup's `SignTool` directive in windows/mahcode.iss.)
param([Parameter(Mandatory = $true)][string[]]$Paths)

Write-Output "Not signed: $($Paths -join ', ')"
