# P3.11.5 — build the Windows shell handler package (thumbnail + preview COM DLL).
#
# Reads `src-tauri/resources/shell/registration-manifest.json` (the registration contract) and
# stages the built DLL where `tauri.windows.conf.json` bundles it. The NSIS installer hook in
# `src-tauri/shell/installer-hooks.nsh` writes the registry entries; `tests/shell_handlers.rs`
# holds the manifest, hook, bundle config and this script to each other.

$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
$manifestPath = Join-Path $root "src-tauri/resources/shell/registration-manifest.json"
if (-not (Test-Path $manifestPath)) {
  throw "registration manifest missing at $manifestPath"
}
$manifest = Get-Content $manifestPath -Raw | ConvertFrom-Json
if ($manifest.handler_dll -ne "docupro_shell.dll") {
  throw "manifest handler_dll is $($manifest.handler_dll); the hook and bundle expect docupro_shell.dll"
}
if ($manifest.read_only -ne $true -or $manifest.network -ne $false) {
  throw "the shell handlers must be read-only and offline"
}
if (@($manifest.handlers).Count -ne 2) {
  throw "the registration manifest must name exactly the thumbnail and preview handlers"
}

$crate = Join-Path $root "src-tauri/shell/Cargo.toml"
cargo build --release --manifest-path $crate --locked
if ($LASTEXITCODE -ne 0) {
  throw "cargo build failed for the shell handler crate"
}

$built = Join-Path $root "src-tauri/shell/target/release/$($manifest.handler_dll)"
if (-not (Test-Path $built)) {
  throw "the shell handler build produced no $($manifest.handler_dll) at $built"
}

$stagedDir = Join-Path $root "src-tauri/resources/shell"
New-Item -ItemType Directory -Force -Path $stagedDir | Out-Null
$staged = Join-Path $stagedDir $manifest.handler_dll
Copy-Item -Path $built -Destination $staged -Force
if (-not (Test-Path $staged)) {
  throw "the shell handler package was not staged at $staged"
}
Write-Host "shell handler package staged: $staged ($((Get-Item $staged).Length) bytes)"
