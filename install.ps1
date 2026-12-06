# Pioneers MC installer for Windows (PowerShell).
# Uses a prebuilt .exe from .\dist (or next to this script), otherwise builds
# from source if Go is installed. The installer shows the EULA and asks you to
# accept it before anything is installed.
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$arch = if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64') { 'arm64' } else { 'amd64' }
$bin = $null
foreach ($c in "dist\pioneers-mc-windows-$arch.exe", "pioneers-mc-windows-$arch.exe", "pioneers-mc.exe") {
  if (Test-Path $c) { $bin = $c; break }
}
if (-not $bin) {
  if (-not (Get-Command go -ErrorAction SilentlyContinue)) { throw 'No prebuilt binary found and Go is not installed.' }
  Write-Host 'Building from source...'
  New-Item -ItemType Directory -Force dist | Out-Null
  go build -trimpath -ldflags='-s -w' -o dist\pioneers-mc.exe .\cmd\pioneers-mc
  $bin = 'dist\pioneers-mc.exe'
}
& ".\$bin" install @args
