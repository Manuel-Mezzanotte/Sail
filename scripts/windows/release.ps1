# Sail for the PCs with Windows (x64): the release build, with the C runtime
# inside sail.exe, packed as dist\Sail-windows-x64.zip with its version in
# dist\version.txt, for scripts\windows\install.ps1 to download.
#
#   powershell -ExecutionPolicy Bypass -File scripts\windows\release.ps1
#
# It runs where the Windows build runs: the virtual machine (vm.sh release)
# or a PC with Rust and Visual Studio's Build Tools for x64.
$ErrorActionPreference = 'Stop'
$root = Resolve-Path (Join-Path $PSScriptRoot '..\..')
Set-Location $root
$target = 'x86_64-pc-windows-msvc'
cargo build --release -p sail --target $target
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
$exe = Join-Path $root "target\$target\release\sail.exe"
$dist = Join-Path $root 'dist'
New-Item -ItemType Directory -Force $dist | Out-Null
$zip = Join-Path $dist 'Sail-windows-x64.zip'
if (Test-Path $zip) { Remove-Item $zip }
Compress-Archive -Path $exe -DestinationPath $zip
$version = (Get-Item $exe).VersionInfo.ProductVersion
Set-Content -Path (Join-Path $dist 'version.txt') -Value $version -NoNewline
$size = [math]::Round((Get-Item $zip).Length / 1MB, 1)
"Sail $version per Windows x64: $zip ($size MB)"
