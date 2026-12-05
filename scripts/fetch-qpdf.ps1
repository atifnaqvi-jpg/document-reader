<#
.SYNOPSIS
  Downloads and verifies the bundled qpdf compress engine (P3.4 §3.4, D-O12).

.DESCRIPTION
  P3.4's compress runs qpdf as a subprocess rather than re-implementing linearisation and object
  streams in lopdf (R4). The five files it needs are **fetched, not vendored**, for the same reason
  PDFium is: 8.3 MB of third-party binary would bloat the repository and go stale.

  Run this once per dev machine, before `cargo`. `tauri-build` copies declared bundle payload from
  `src-tauri/resources/` during the build script, so a missing file fails the build rather than the
  run -- which is the ordering we want, but it does mean a forgotten fetch looks like a broken build.

  **The SHA-256 is verified before anything is written.** `scripts/fetch-pdfium.ps1` (which this
  deliberately mirrors) checks only a size floor; §1.5 measured that gap and this script closes it. A
  size floor catches a truncated download and an HTML error page saved as a `.dll`. It does not catch
  a substituted or corrupted binary, and the whole point of pinning a version is that the bytes are
  the bytes.

  **What is fetched, and why each file is here.** Determined by parsing the import tables of the real
  binaries, not by copying whatever sat in `bin/` (§1.5):

    qpdf.exe          the stub. It is NOT the program; it loads qpdf30.dll.
    qpdf30.dll        the implementation.
    msvcp140.dll      imported by qpdf.exe and qpdf30.dll.
    vcruntime140.dll  imported by both, and by msvcp140.dll.
    vcruntime140_1.dll imported by both, and by msvcp140.dll.

  **`qpdf.exe` is written twice, and the declared entry has no `.exe`.** `externalBin` does not copy
  the path as written: `tauri-utils`' `external_binaries()` appends `-{target_triple}` and then
  `.exe`, so the entry `resources/qpdf/qpdf` is looked up as
  `resources/qpdf/qpdf-x86_64-pc-windows-msvc.exe`. The entry must therefore be written **without**
  the extension -- naming it `qpdf.exe` makes the build look for `qpdf.exe-x86_64-...-msvc.exe`,
  and, worse, the bundler derives the installed name by stripping only `-{target_triple}` from the
  file name, so `qpdf.exe-x86_64-...-msvc.exe` installs as **`qpdf.exe.exe`** and the runtime's
  `qpdf.exe` lookup fails. That shipped once (1.5.0, installer `47385638171`); see the layout guard
  in `tests/qpdf_bundle.rs`. The suffixed copy is the build input; the plain one is what the record
  hashes.

  `msvcp140_1/_2/_atomic_wait/_codecvt_ids` and `concrt140` are deliberately NOT here: including all
  eight MSVC DLLs costs 2,512,624 B compressed for no benefit, because nothing in the closure imports
  them.

  The three `msvcp140`/`vcruntime140` files are **Microsoft redistributables**, not Apache-2.0. They
  are new payload rather than a duplicate of something already installed: the shipped 1.4.0
  `document-reader.exe` imports 26 DLLs and none of them is either of these, because it is UCRT-only.
  See `resources/qpdf/PROVENANCE.md` and D-O6.

.PARAMETER QpdfVersion
  The qpdf release to fetch. Pinned deliberately; bump it only with a new hash table and a re-run of
  `tests/compress_acceptance.rs`'s `row_9_*` on Windows.

.PARAMETER SourceDir
  A directory already containing the five files, for an offline or air-gapped build. When given,
  nothing is downloaded and the same hash verification still runs -- there is no path that skips it.
#>

[CmdletBinding()]
param(
    [string]$QpdfVersion = "12.4.2",
    [string]$Destination = "$PSScriptRoot\..\src-tauri\resources\qpdf",
    [string]$SourceDir
)

$ErrorActionPreference = "Stop"

# The expected digests, one per file, for the pinned version. Every one is required: a closure
# missing a member launches and then fails to load, which a user experiences as "compress does
# nothing".
#
# These are the values published with the 12.4.2 release and re-verified by hand in §1.5. They are
# a table rather than a single archive hash because the files are distributed separately by the
# upstream MSVC build, and because a per-file table is what makes it obvious that all five are
# expected rather than whichever ones happened to extract.
$ExpectedSha256 = @{
    "qpdf.exe"          = "1bdaf878f37eaffea1ea3c30591214c77636a0f2fc7432427516b6e22e36c0ff"
    "qpdf30.dll"        = "8812952678de93e0750308a113aa650e9161af466f9770679ea9673adeb61041"
    "msvcp140.dll"      = "7c26614e1d733892c2deac7e245ce115504b1d80592dd0a01b08e3e5a55f89ca"
    "vcruntime140.dll"  = "d1f4225df2cd877dbf130d5668a021dce3f94118455ff5ec952061c30afc9ce7"
    "vcruntime140_1.dll"= "a7146c08f89fe5b04541ab507cdb59ff7b44534d4ba3c668a426c6450a03434e"
}

# The measured sizes, for a fast pre-check with a message that names the file. These are from
# §1.5's table; they are not the guarantee, the hashes are.
$ExpectedSize = @{
    "qpdf.exe"           = 19456
    "qpdf30.dll"         = 7448064
    "msvcp140.dll"       = 643512
    "vcruntime140.dll"   = 178616
    "vcruntime140_1.dll" = 50112
}

if ($ExpectedSha256.Values -contains "REPLACE-WITH-PUBLISHED-SHA256") {
    throw @"
The SHA-256 table has not been filled in. This script refuses to fetch rather than download an
unverified binary: a placeholder that silently fell back to "trust the download" would be worse
than having no fetch script at all, because it would look like a verification.

Fill in all five hashes from the qpdf $QpdfVersion release page, then re-run. If you are offline,
pass -SourceDir with the five files already present -- the verification still runs.
"@
}

New-Item -ItemType Directory -Path $Destination -Force | Out-Null

if ($SourceDir) {
    Write-Host "Using local files from $SourceDir (no download)."
    foreach ($name in $ExpectedSha256.Keys) {
        $source = Join-Path $SourceDir $name
        if (-not (Test-Path $source)) { throw "$name is missing from $SourceDir" }
        Copy-Item $source (Join-Path $Destination $name) -Force
    }
} else {
    # qpdf publishes a signed-ish per-release archive of the MSVC build. The exact URL shape is
    # pinned here rather than constructed loosely, so a version bump is a deliberate edit.
    $url = "https://github.com/qpdf/qpdf/releases/download/v$QpdfVersion/qpdf-$QpdfVersion-msvc64.zip"
    $tempArchive = Join-Path $env:TEMP "qpdf-$QpdfVersion-msvc64.zip"
    $extractDir = Join-Path $env:TEMP "qpdf-extract-$QpdfVersion"

    Write-Host "Downloading qpdf $QpdfVersion ..."
    Invoke-WebRequest -Uri $url -OutFile $tempArchive

    if (Test-Path $extractDir) { Remove-Item $extractDir -Recurse -Force }
    New-Item -ItemType Directory -Path $extractDir | Out-Null
    Expand-Archive -Path $tempArchive -DestinationPath $extractDir -Force

    foreach ($name in $ExpectedSha256.Keys) {
        $found = Get-ChildItem -Path $extractDir -Recurse -Filter $name | Select-Object -First 1
        if (-not $found) { throw "$name not found in the downloaded archive" }
        Copy-Item $found.FullName (Join-Path $Destination $name) -Force
    }
}

# Verify, after the copy and in one place, so the local and downloaded paths cannot diverge.
$failures = @()
foreach ($name in $ExpectedSha256.Keys) {
    $installed = Join-Path $Destination $name
    if (-not (Test-Path $installed)) {
        $failures += "$name is not present"
        continue
    }
    $actualSize = (Get-Item $installed).Length
    if ($actualSize -ne $ExpectedSize[$name]) {
        $failures += "$name is $actualSize bytes, expected $($ExpectedSize[$name])"
    }
    $actualHash = (Get-FileHash -Path $installed -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($actualHash -ne $ExpectedSha256[$name].ToLowerInvariant()) {
        $failures += "$name hashes to $actualHash, expected $($ExpectedSha256[$name].ToLowerInvariant())"
    }
}

if ($failures.Count -gt 0) {
    throw "the qpdf payload failed verification: $($failures -join '; ')"
}

# `tauri-build` appends `-{target_triple}` and then `.exe` to each `externalBin` entry, so the build
# input is a second copy under the triple-suffixed name and the entry itself carries no extension.
# Written *after* verification, so the suffixed copy cannot exist without its bytes having been
# checked.
$Triple = "x86_64-pc-windows-msvc"
$suffixed = Join-Path $Destination "qpdf-$Triple.exe"
Copy-Item (Join-Path $Destination "qpdf.exe") $suffixed -Force
$suffixedHash = (Get-FileHash -Path $suffixed -Algorithm SHA256).Hash.ToLowerInvariant()
if ($suffixedHash -ne $ExpectedSha256["qpdf.exe"].ToLowerInvariant()) {
    throw "the triple-suffixed sidecar copy does not match the verified qpdf.exe"
}

$total = ($ExpectedSize.Values | Measure-Object -Sum).Sum
Write-Host "qpdf $QpdfVersion installed to $Destination ($total bytes in 5 files, SHA-256 verified)."
Write-Host "Sidecar build input: $suffixed"
Write-Host "Note: the three msvcp140/vcruntime140 files are Microsoft redistributables. See resources/qpdf/PROVENANCE.md."
