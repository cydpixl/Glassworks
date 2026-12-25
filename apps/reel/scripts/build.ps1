# Builds Reel into dist\. Add -Install to install it for this user as well.
param([switch]$Install)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
Push-Location $root
try {
    cargo build --release
    if ($LASTEXITCODE) { throw 'The build failed' }
    New-Item -ItemType Directory -Force dist | Out-Null
    Copy-Item target\release\reel.exe, vendor\mpv\libmpv-2.dll, LICENSES.txt dist -Force
    if ($Install) { (Start-Process "$root\dist\reel.exe" '--install' -PassThru).WaitForExit() } # -Wait would also wait for the helper it starts
    Get-ChildItem dist | Select-Object Name, Length
} finally { Pop-Location }
