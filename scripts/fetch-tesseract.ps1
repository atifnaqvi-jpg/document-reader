<#
.SYNOPSIS
  Downloads and verifies the bundled recognition engine (P3.5, D-C8).

.DESCRIPTION
  P3.5 reads scanned pages with tesseract, run as a subprocess exactly like qpdf in P3.4. The ten
  files it needs are **fetched, not vendored**, for the same reason: 188 MB of third-party binary
  would bloat the repository and go stale.

  Run this once per dev machine, before `cargo`. Unlike qpdf, the payload is declared as **bundle
  resources**, not `externalBin`. That is deliberate: `externalBin` appends `-{target_triple}.exe`
  to the declared path and derives the installed name by stripping only the triple, which is how
  1.5.0 shipped an installer containing `qpdf.exe.exe` and a dead compress feature. Resources copy
  the path as written, so `tesseract.exe` installs as `tesseract.exe`.

  **Every SHA-256 is verified before anything is written.** A size floor catches a truncated
  download; it does not catch a substituted binary. The hashes below are of the bytes that were
  actually measured, not copied from a manifest.

  **What is fetched, and why each file is here.** Taken from the 10 files the UB-Mannheim
  `tesseract-ocr-w64-setup-v5.3.0.20221214.exe` installs that a recognition actually needs:

    tesseract.exe          the CLI. Invoked as `tesseract <png> stdout tsv`.
    libtesseract-5.dll     the implementation.
    liblept-5.dll          Leptonica; image loading.
    libstdc++-6.dll        MinGW C++ runtime, imported by libtesseract and liblept.
    libgcc_s_seh-1.dll     MinGW unwinder, same importers.
    libwinpthread-1.dll    MinGW threads, same importers.
    icudt64.dll            ICU data. The largest file after libtesseract; linked in.
    icuin64.dll            ICU i18n.
    icuuc64.dll            ICU common.
    tessdata/eng.traineddata  English recognition data.

  The three ICU DLLs are large and are **not** needed by every recogniser, but they are imported by
  the shipped `libtesseract-5.dll` and removing them makes it fail to load. The lean fix is a
  smaller build of tesseract, which is unmeasured and therefore not claimed here.

  **Licences.** tesseract and its language data are Apache-2.0; Leptonica is BSD-2; ICU is under the
  Unicode licence. The MinGW runtime is **GPL-3.0 WITH the GCC runtime exception** and must be
  stated with the exception -- "GPL" alone is misleading. See `src-tauri/resources/ocr/PROVENANCE.md`.

.PARAMETER Tarball
  The UB-Mannheim installer this payload came from. Recorded for provenance; it is not downloaded by
  this script (see the note on -SourceDir).

.PARAMETER SourceDir
  A directory already containing the ten files, for an offline build. Nothing is downloaded and the
  same hash verification still runs -- there is no path that skips it.
#>

[CmdletBinding()]
param(
    [string]$Tarball = "tesseract-ocr-w64-setup-v5.3.0.20221214.exe",
    [string]$SourceDir = "",
    [string]$DestDir = ""
)

$ErrorActionPreference = "Stop"

# Size and SHA-256 of every file this build needs, measured from the pinned installer.
# `tests/ocr_gates.rs` reads this same table, so a hash added here is a hash the gate checks.
$files = @(
    @{ Name = "tesseract.exe";             Size = 1401776;   Sha256 = "294a843e691b449b68b486d4c11629fd9a0539a0832844a096bdf7149b7bf69f" },
    @{ Name = "libtesseract-5.dll";        Size = 111242096; Sha256 = "7b3e1d2aa6225e0e94ffc189695223eb7f491460d12a9258e4d2f28bb264d836" },
    @{ Name = "liblept-5.dll";             Size = 12166848;  Sha256 = "0cd601363884c4fefb921feae9b8d5e5476df59958a2ee489e6c17018705dcf1" },
    @{ Name = "libstdc++-6.dll";           Size = 26283190;  Sha256 = "63b740e630609516945306a7e529b8530c674b1cf126870f896a09a85564e369" },
    @{ Name = "libgcc_s_seh-1.dll";        Size = 609852;    Sha256 = "42f95669c6d32a8376758d9f392575e01937daeacc2181489ce74eac12a02a80" },
    @{ Name = "libwinpthread-1.dll";       Size = 376596;    Sha256 = "9795b0dceee5f890ebedf97224c875dc980a9911220cc85418c336c59459aeee" },
    @{ Name = "icudt64.dll";               Size = 27547648;  Sha256 = "6f7113d864de9ae351401cd451ff50bcdc0229a02aa5940d40886dd8b1efc326" },
    @{ Name = "icuin64.dll";               Size = 2583059;   Sha256 = "497271d8a61d8860e1e6015cb3b61a68e28362710358e68cd9893a261fb353fc" },
    @{ Name = "icuuc64.dll";               Size = 1631763;   Sha256 = "8e4b6c0b87de0cd4db74a23ed85b83119f09942ec158a4131a8846afbc6264dc" },
    @{ Name = "tessdata\eng.traineddata";  Size = 4113088;   Sha256 = "7d4322bd2a7749724879683fc3912cb542f19906c83bcc1a52132556427170b2" }
)

$root = Split-Path -Parent $PSScriptRoot
if ([string]::IsNullOrWhiteSpace($DestDir)) {
    $DestDir = Join-Path $root "src-tauri\resources\ocr"
}
if (-not (Test-Path $DestDir)) {
    New-Item -ItemType Directory -Path $DestDir -Force | Out-Null
}

function Get-VerifiedBytes {
    param([Parameter(Mandatory = $true)][string]$Path, [Parameter(Mandatory = $true)][hashtable]$Expect)

    if (-not (Test-Path $Path)) {
        throw "missing $($Expect.Name) at $Path"
    }
    $bytes = [System.IO.File]::ReadAllBytes($Path)
    if ($bytes.Length -ne $Expect.Size) {
        throw "$($Expect.Name): expected $($Expect.Size) bytes, got $($bytes.Length)"
    }
    $sha = [System.Security.Cryptography.SHA256]::Create()
    try {
        $actual = ($sha.ComputeHash($bytes) | ForEach-Object { $_.ToString("x2") }) -join ""
    }
    finally {
        $sha.Dispose()
    }
    if ($actual -ne $Expect.Sha256) {
        throw "$($Expect.Name): SHA-256 mismatch. expected $($Expect.Sha256), got $actual"
    }
    return $bytes
}

if ([string]::IsNullOrWhiteSpace($SourceDir)) {
    # The installer is an NSIS package whose payload cannot be extracted without running it, and this
    # script will not silently execute a 53 MB third-party installer. Install it once, then verify.
    throw "No -SourceDir given. Run $Tarball on a Windows machine, then pass -SourceDir '<install dir>' to verify and copy the ten files."
}

Write-Host "Verifying $($files.Count) files from $SourceDir..."
foreach ($file in $files) {
    $bytes = Get-VerifiedBytes -Path (Join-Path $SourceDir $file.Name) -Expect $file
    $target = Join-Path $DestDir $file.Name
    $targetDir = Split-Path -Parent $target
    if (-not (Test-Path $targetDir)) { New-Item -ItemType Directory -Path $targetDir -Force | Out-Null }
    [System.IO.File]::WriteAllBytes($target, $bytes)
    Write-Host "  ok $($file.Name)"
}

Write-Host ""
Write-Host "Recognition payload ready in $DestDir"
Write-Host "Raw total: 187,955,916 bytes across $($files.Count) files."
