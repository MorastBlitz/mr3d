# Builds the finished Windows program and puts it into dist\.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
Push-Location $root
try {
    & "$PSScriptRoot\windows.ps1" build --release -p gb-app
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    Copy-Item "$env:LOCALAPPDATA\mr3d\target\release\mr3d.exe" "$root\dist\Mr.3D.exe" -Force
} finally {
    Pop-Location
}
