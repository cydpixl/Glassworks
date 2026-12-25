# Builds the five apps and packs them into dist\Glassworks.exe.
#   pwsh scripts/build.ps1               everything
#   pwsh scripts/build.ps1 -Only pulse   one app, into apps\pulse\dist
#   pwsh scripts/build.ps1 -Jobs 4       leaves processor cores for other work
param([ValidateSet('cut', 'stow', 'reel', 'pulse', 'glint')][string]$Only, [int]$Jobs = 0)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
if ($Jobs) { $env:CARGO_BUILD_JOBS = $Jobs }
# no folder names of this PC inside the programs
$cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$HOME\.cargo" }
$env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$cargo=cargo$([char]0x1f)--remap-path-prefix=$root=glassworks$([char]0x1f)--remap-path-prefix=$HOME=home"

function Get-Mpv {
    $to = "$root\apps\reel\vendor\mpv"
    if (Test-Path "$to\libmpv-2.dll") { return }
    $name = 'mpv-dev-lgpl-x86_64-20261224-git-af4a2cd749.7z'
    $sum = '5ab4db003d5f4b36f51c73ca6260df5b7f84de719239f05c30d5dd7b860dd51a'
    # the maker keeps builds for some weeks; MPV_URL can name another place that has the same file
    $url = if ($env:MPV_URL) { $env:MPV_URL } else { "https://github.com/zhongfly/mpv-winbuild/releases/download/2026-12-24-af4a2cd749/$name" }
    New-Item -ItemType Directory -Force $to | Out-Null
    $file = "$to\$name"
    Invoke-WebRequest $url -OutFile $file
    if ((Get-FileHash $file).Hash -ne $sum) { Remove-Item $file; throw 'The mpv download is not the file it should be' }
    & "$env:SystemRoot\System32\tar.exe" -xf $file -C $to
    if ($LASTEXITCODE) { throw 'mpv could not be unpacked' }
    Remove-Item $file
}
function Build-App($name) {
    Push-Location "$root\apps\$name"
    try {
        cargo build --release --locked --workspace
        if ($LASTEXITCODE) { throw "$name did not build" }
        Remove-Item dist -Recurse -Force -ErrorAction Ignore
        New-Item -ItemType Directory dist | Out-Null
        Copy-Item "target\release\$name.exe", LICENSES.txt dist
        if ($name -eq 'reel') { Copy-Item vendor\mpv\libmpv-2.dll dist }
        if ($name -eq 'glint') { Copy-Item target\release\glintcam.dll dist }
    } finally { Pop-Location }
}

if (-not $Only -or $Only -eq 'reel') { Get-Mpv }
foreach ($a in $(if ($Only) { $Only } else { 'cut', 'stow', 'reel', 'pulse', 'glint' })) { Build-App $a }
if ($Only) { return }

Push-Location "$root\apps\glassworks"
try {
    cargo run --release --locked --example pack -- cut=../cut/dist stow=../stow/dist reel=../reel/dist pulse=../pulse/dist glint=../glint/dist
    if ($LASTEXITCODE) { throw 'The apps could not be packed' }
    cargo build --release --locked
    if ($LASTEXITCODE) { throw 'Glassworks did not build' }
} finally { Pop-Location }
New-Item -ItemType Directory -Force "$root\dist" | Out-Null
Copy-Item "$root\apps\glassworks\target\release\glassworks.exe" "$root\dist\Glassworks.exe" -Force
"$((Get-FileHash "$root\dist\Glassworks.exe").Hash.ToLower())  Glassworks.exe" | Set-Content "$root\dist\SHA256SUMS.txt"
Get-ChildItem "$root\dist" | Select-Object Name, Length
