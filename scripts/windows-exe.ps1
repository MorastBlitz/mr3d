# Builds the finished Windows program and puts it into dist\.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
Push-Location $root
try {
    & "$PSScriptRoot\windows.ps1" build --release -p gb-app
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    Copy-Item "$env:LOCALAPPDATA\solid-builder\target\release\solid-builder.exe" "$root\dist\Solid Builder.exe" -Force
} finally {
    Pop-Location
}
