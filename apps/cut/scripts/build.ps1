# Builds Cut into dist\. Add -Install to install it as well; Windows will ask for permission once.
param([switch]$Install)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
Push-Location $root
try {
    cargo build --release
    if ($LASTEXITCODE) { throw 'The build failed' }
    New-Item -ItemType Directory -Force dist | Out-Null
    Copy-Item target\release\cut.exe, LICENSES.txt dist -Force
    if ($Install) {
        $p = Start-Process "$root\dist\cut.exe" '--install' -Verb RunAs -PassThru -Wait
        if ($p.ExitCode) { throw 'Not installed' }
    }
    Get-ChildItem dist | Select-Object Name, Length
} finally { Pop-Location }
