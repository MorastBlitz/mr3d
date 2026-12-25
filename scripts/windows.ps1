# Runs cargo on Windows, e.g.:  scripts\windows.ps1 run --release -p gb-app
# Requires Rust, CMake and the Visual Studio C++ Build Tools.

# Read PATH fresh and drop stray quotes: one unmatched quote makes every entry
# after it invisible to build scripts, which then cannot find cmake.
$env:Path = (@(
    [Environment]::GetEnvironmentVariable('Path', 'Machine')
    [Environment]::GetEnvironmentVariable('Path', 'User')
    "$env:USERPROFILE\.cargo\bin"
) -join ';').Replace('"', '')

# Keep build output on the local disk; the sources may live on a network share.
$env:CARGO_TARGET_DIR = "$env:LOCALAPPDATA\solid-builder\target"

cargo @args
exit $LASTEXITCODE
