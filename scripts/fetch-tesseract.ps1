<#
.SYNOPSIS
  Downloads and verifies the bundled recognition engine (P3.5, D-C8).

.DESCRIPTION
  P3.5 reads scanned pages with tesseract, run as a subprocess exactly like qpdf in P3.4. The
  files it needs are **fetched, not vendored**, for the same reason: 196 MB of third-party binary
  would bloat the repository and go stale.

  Run this once per dev machine, before `cargo`. Unlike qpdf, the payload is declared as **bundle
  resources**, not `externalBin`. That is deliberate: `externalBin` appends `-{target_triple}.exe`
  to the declared path and derives the installed name by stripping only the triple, which is how
  1.5.0 shipped an installer containing `qpdf.exe.exe` and a dead compress feature. Resources copy
  the path as written, so `tesseract.exe` installs as `tesseract.exe`.

  **Every SHA-256 is verified before anything is written.** A size floor catches a truncated
  download; it does not catch a substituted binary. The hashes below are of the bytes that were
  actually measured, not copied from a manifest.

  **What is fetched, and why each file is here.** These are the thirty-two entries reachable from
  `tesseract.exe` through its **static import table** in the UB-Mannheim
  `tesseract-ocr-w64-setup-v5.3.0.20221214.exe`, computed by walking the imports of every module
  and taking the transitive closure. That is a stronger rule than "the files a recognition seems
  to need", and it is the rule that matters.

  It is also the rule this list got wrong first. The payload originally shipped ten files — the
  engine, Leptonica, the MinGW runtime and ICU — chosen by reading. `tesseract.exe` and
  `libtesseract-5.dll` both statically import `libarchive-13.dll` and `libcurl-4.dll`, and
  `liblept-5.dll` imports seven image codecs. None of them were on the list, so on Windows the
  loader refused the process before `main` ran: exit `0xC0000135` (`STATUS_DLL_NOT_FOUND`) with an
  empty stderr, which the indexer reported as "this page was unreadable" for every scanned page.
  The list was self-consistent, the record agreed with it, and the gate was green the whole time.

    tesseract.exe          the CLI. Invoked as `tesseract <png> stdout tsv`.
    libtesseract-5.dll     the implementation.
    liblept-5.dll          Leptonica; image loading.
    libstdc++-6.dll        MinGW C++ runtime, imported by libtesseract and liblept.
    libgcc_s_seh-1.dll     MinGW unwinder, same importers.
    libwinpthread-1.dll    MinGW threads, same importers.
    icudt64.dll            ICU data. The largest file after libtesseract; linked in.
    icuin64.dll            ICU i18n.
    icuuc64.dll            ICU common.
    libarchive-13.dll      imported by tesseract.exe and libtesseract; archive and image input.
    libcurl-4.dll          imported by tesseract.exe and libtesseract; remote input.
    zlib1.dll              imported by liblept, libarchive and libcurl.
    iconv.dll, libintl-8.dll, libunistring-2.dll, libidn2-0.dll, libnghttp2-14.dll
                           libcurl/libarchive's own text and protocol dependencies.
    libxml2-2.dll          libarchive, XML input.
    libbz2-1.dll, liblz4-1.dll, liblzma-5.dll, liblzo2-2.dll, libzstd-1.dll
                           libarchive's compression codecs.
    libgif-7.dll, libjpeg-8.dll, libjbig-2.dll, libopenjp2.dll, libpng16-16.dll,
    libtiff-5.dll, libwebp-7.dll, zlib1.dll
                           Leptonica's image codecs.
    tessdata/eng.traineddata  English recognition data.

  `libarchive-13.dll` and `libcurl-4.dll` are why the engine's file reader works at all; the image
  codecs are why it can decode a page that was scanned to JPEG or TIFF. Removing any of them makes
  the engine fail to start rather than fail on one format, because these are static imports and
  not delay-loaded ones — verified: `tesseract.exe`'s delay-import directory is empty (RVA 0,
  size 0). `tests/ocr_gates.rs::every_dll_the_payload_binaries_import_is_shipped` now walks that
  same closure, so an omission fails the suite instead of the installer.

  The three ICU DLLs are large and are **not** needed by every recogniser, but they are imported by
  the shipped `libtesseract-5.dll` and removing them makes it fail to load. The lean fix is a
  smaller build of tesseract, which is unmeasured and therefore not claimed here.

  **Licences.** tesseract and its language data are Apache-2.0; Leptonica is BSD-2; ICU is under the
  Unicode licence. The MinGW runtime is **GPL-3.0 WITH the GCC runtime exception** and must be
  stated with the exception -- "GPL" alone is misleading.

  **The transitive closure pulls in copyleft that the original ten-file list did not.** This is
  recorded, not resolved. Three of the added files are not permissive, and none of them can be
  simply dropped, because each is a *static* import of a file that is itself required:

    libidn2-0.dll    GPL-3.0-or-later, imported by libcurl-4.dll.
    libjbig-2.dll    GPL-2.0-or-later (JBIG-KIT, per its own banner), imported by libtiff-5.dll.
    liblzo2-2.dll    GPL-2.0-or-later, imported by libarchive-13.dll.

  `iconv.dll`, `libintl-8.dll` and `libunistring-2.dll` are LGPL. LGPL is satisfiable for a
  dynamically linked DLL by relinking, but the GPL ones are a distribution question about the
  product, not a packaging question about this script, and are **not** something this file may
  settle on its own. See the licence section of `src-tauri/resources/ocr/PROVENANCE.md`.

.PARAMETER Tarball
  The UB-Mannheim installer this payload came from. Downloaded and extracted with 7-Zip; it is
  **never executed**. See the note on extraction below.

.PARAMETER SourceDir
  A directory already containing the thirty-two entries, for an offline build. Nothing is downloaded and the
  same hash verification still runs -- there is no path that skips it.

.PARAMETER SkipDownload
  Extract from a cached installer in `$env:TEMP` instead of downloading it again.

.NOTES
  **Extraction does not execute the installer.** An earlier version of this script refused to fetch
  at all, on the stated premise that "the installer is an NSIS package whose payload cannot be
  extracted without running it". That premise was measured and is **false**: `7z x` on the pinned
  installer yields `tesseract.exe`, the DLLs and `tessdata/eng.traineddata`, and all thirty-two entries hash
  to the values recorded below. So the payload can be fetched on a build machine without ever
  running a 53 MB third-party binary, which is what CI needs -- the earlier design left both
  workflows with no payload and the bundler failed the build script before a single test ran.

  The installer itself is verified by SHA-256 before extraction. Its hash is pinned below.
#>

[CmdletBinding()]
param(
    [string]$Tarball = "tesseract-ocr-w64-setup-v5.3.0.20221214.exe",
    [string]$SourceDir = "",
    [string]$DestDir = "",
    [switch]$SkipDownload
)

$ErrorActionPreference = "Stop"

# The installer, pinned. Verified before it is opened, because a substituted archive is exactly the
# threat a per-file hash check would otherwise catch only after extraction had already run.
$installerUrl = "https://digi.bib.uni-mannheim.de/tesseract/tesseract-ocr-w64-setup-v5.3.0.20221214.exe"
$installerSha256 = "175a326853f87474132c284072a821dd819c63b707b01879b309f80bd6c0ab1e"
$installerSize = 53398368

# Size and SHA-256 of every file this build needs, measured from the pinned installer.
# `tests/ocr_gates.rs` reads this same table, so a hash added here is a hash the gate checks.
$files = @(
    @{ Name = "iconv.dll";                Size = 33792; Sha256 = "806b29c2da610a1f8145dc7934f779dd7a569e4a95beac6433d72a833b01feac" },
    @{ Name = "icudt64.dll";              Size = 27547648; Sha256 = "6f7113d864de9ae351401cd451ff50bcdc0229a02aa5940d40886dd8b1efc326" },
    @{ Name = "icuin64.dll";              Size = 2583059; Sha256 = "497271d8a61d8860e1e6015cb3b61a68e28362710358e68cd9893a261fb353fc" },
    @{ Name = "icuuc64.dll";              Size = 1631763; Sha256 = "8e4b6c0b87de0cd4db74a23ed85b83119f09942ec158a4131a8846afbc6264dc" },
    @{ Name = "libarchive-13.dll";        Size = 776211; Sha256 = "00f394542b7036210f159bf583550bcf4e3f6fbc3d603d97ac7116d52b2fe5ec" },
    @{ Name = "libbz2-1.dll";             Size = 71168; Sha256 = "ba76e2126aa0e0362fb5ca3ba405ff6a7e9e1cb8db40918048e35b6984630a50" },
    @{ Name = "libcurl-4.dll";            Size = 570880; Sha256 = "b710a70a1745cebd7d8fecd344cc4a4d24f154df05e3822da873bd6742ab8bb7" },
    @{ Name = "libgcc_s_seh-1.dll";       Size = 609852; Sha256 = "42f95669c6d32a8376758d9f392575e01937daeacc2181489ce74eac12a02a80" },
    @{ Name = "libgif-7.dll";             Size = 39955; Sha256 = "6a57339650903245d86ee3351694e9732c7eca53bb5040027e29fe0f714f8abb" },
    @{ Name = "libidn2-0.dll";            Size = 148992; Sha256 = "b165fafa21ae9059a15462879efa41f29e84640be31976d555965b0694bd6ca2" },
    @{ Name = "libintl-8.dll";            Size = 132608; Sha256 = "d4af85fbd8b6c3d789e0cc814fccbcb793bcfb0f34289093c1dcaeafe664c8f2" },
    @{ Name = "libjbig-2.dll";            Size = 57344; Sha256 = "b05159c2f94807498e577b617dde7e84ecd45a1e719690356c70180b5d9221b5" },
    @{ Name = "libjpeg-8.dll";            Size = 414720; Sha256 = "4e07e2bd20b32ebf7bcfe308a31af86c097c1e3ecab29f71365dfc55039d87be" },
    @{ Name = "liblept-5.dll";            Size = 12166848; Sha256 = "0cd601363884c4fefb921feae9b8d5e5476df59958a2ee489e6c17018705dcf1" },
    @{ Name = "liblz4-1.dll";             Size = 124416; Sha256 = "0d72a02dbdf68dec140e79d981e51492495cd4d0c11eba404dc90b3071103ed1" },
    @{ Name = "liblzma-5.dll";            Size = 148480; Sha256 = "fc690e6ead8686563d7ae9a32fd16844b66d1edf24ac8cfea993a33f9a8e0fb0" },
    @{ Name = "liblzo2-2.dll";            Size = 139795; Sha256 = "3c9a99d48e1d4aaa34e5d408e79c50cdb83fd6b9ab8b3a196efd6c97af8a7527" },
    @{ Name = "libnghttp2-14.dll";        Size = 140800; Sha256 = "62d63cd9e02538b67bc89f59453155190b10f54db2bf9cc7a148a944994350a5" },
    @{ Name = "libopenjp2.dll";           Size = 384000; Sha256 = "720bb3256672440f56a9d1cd65beb9d3306c04948020272d666080858feace6f" },
    @{ Name = "libpng16-16.dll";          Size = 219648; Sha256 = "a06859349fbfa1ab9da9786bc8da497d3a6df5d8ec57618f13b8b915b31731a5" },
    @{ Name = "libstdc++-6.dll";          Size = 26283190; Sha256 = "63b740e630609516945306a7e529b8530c674b1cf126870f896a09a85564e369" },
    @{ Name = "libtesseract-5.dll";       Size = 111242096; Sha256 = "7b3e1d2aa6225e0e94ffc189695223eb7f491460d12a9258e4d2f28bb264d836" },
    @{ Name = "libtiff-5.dll";            Size = 451072; Sha256 = "529b42e0de164c5f4c9e2a80587cb82dc1fa69755fc4fcdd75f6616c810a18c3" },
    @{ Name = "libunistring-2.dll";       Size = 1829888; Sha256 = "29f2a7b9ac87e86a8bbf0f29d36afd3479b8960702a5436a107807ed317dc626" },
    @{ Name = "libwebp-7.dll";            Size = 426496; Sha256 = "8de24b18100ead0650d3e60897ecd2a6f8a7e3db5b0631f994a62f9a9698a574" },
    @{ Name = "libwinpthread-1.dll";      Size = 376596; Sha256 = "9795b0dceee5f890ebedf97224c875dc980a9911220cc85418c336c59459aeee" },
    @{ Name = "libxml2-2.dll";            Size = 1255424; Sha256 = "400cce5f57bd3fa8c99ae1e604765e8d80ee031486e60256b6c02dde4b4b10e2" },
    @{ Name = "libzstd-1.dll";            Size = 802323; Sha256 = "46df8fd6fe0a2f44189d21bfa276a0dcc27d692068626b13e5f3af2bdf46f445" },
    @{ Name = "tesseract.exe";            Size = 1401776; Sha256 = "294a843e691b449b68b486d4c11629fd9a0539a0832844a096bdf7149b7bf69f" },
    @{ Name = "zlib1.dll";                Size = 91136; Sha256 = "f562e75b9a3929f1fefd84b2a76399f7e74e6e5dbda11a7657898f41c3a673f6" },
    @{ Name = "tessdata/eng.traineddata"; Size = 4113088; Sha256 = "7d4322bd2a7749724879683fc3912cb542f19906c83bcc1a52132556427170b2" }
    @{ Name = "tessdata/configs/tsv"; Size = 22; Sha256 = "59d079bb75d8b3d7c839a3564580cb559e362c93a9d70f234e421c0c3e767e04" }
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
    # Fetch the installer and extract it with 7-Zip. Executing it is what this script must not do, and
    # 7-Zip makes that unnecessary -- measured, see the .NOTES block.
    $installer = Join-Path $env:TEMP $Tarball
    if ($SkipDownload -and (Test-Path $installer)) {
        Write-Host "Using cached $installer"
    }
    else {
        Write-Host "Downloading $Tarball ..."
        # Disable the progress bar: in CI it turns every chunk into a console write and can multiply
        # the download time by an order of magnitude.
        $previous = $ProgressPreference
        $ProgressPreference = "SilentlyContinue"
        try {
            Invoke-WebRequest -Uri $installerUrl -OutFile $installer -UseBasicParsing
        }
        finally {
            $ProgressPreference = $previous
        }
    }

    $installerBytes = [System.IO.File]::ReadAllBytes($installer)
    if ($installerBytes.Length -ne $installerSize) {
        throw ("installer: expected $installerSize bytes, got $($installerBytes.Length). " +
            "A partial download or an error page saved as .exe would otherwise extract to nothing.")
    }
    $sha = [System.Security.Cryptography.SHA256]::Create()
    try {
        $installerActual = ($sha.ComputeHash($installerBytes) | ForEach-Object { $_.ToString("x2") }) -join ""
    }
    finally {
        $sha.Dispose()
    }
    if ($installerActual -ne $installerSha256) {
        throw "installer: SHA-256 mismatch. expected $installerSha256, got $installerActual"
    }

    # PATH first, then the location GitHub's windows-latest image installs to. Checked rather than
    # assumed: a missing 7-Zip must say so, not fail later as an extraction error.
    $sevenZip = (Get-Command 7z -ErrorAction SilentlyContinue).Source
    if (-not $sevenZip) {
        $candidate = Join-Path $env:ProgramFiles "7-Zip\7z.exe"
        if (Test-Path $candidate) { $sevenZip = $candidate }
    }
    if (-not $sevenZip) {
        throw ("7z was not found on PATH or in Program Files. The payload is extracted, never " +
            "executed, so 7-Zip is required; GitHub's windows-latest image ships it.")
    }
    $extractRoot = Join-Path $env:TEMP "tesseract-extract"
    if (Test-Path $extractRoot) { Remove-Item -Recurse -Force $extractRoot }
    New-Item -ItemType Directory -Path $extractRoot -Force | Out-Null
    Write-Host "Extracting with 7-Zip (the installer is not run) ..."
    & $sevenZip x -y "-o$extractRoot" $installer | Out-Null
    if ($LASTEXITCODE -ne 0) {
        throw "7z exited $LASTEXITCODE while extracting $installer"
    }
    $SourceDir = $extractRoot
}

Write-Host "Verifying $($files.Count) files from $SourceDir..."
foreach ($file in $files) {
    # 7-Zip lays the archive out at the root, but an installation directory is passed as-is, and the
    # two differ: `tessdata\eng.traineddata` is one path. Both flatten the same way here.
    $bytes = Get-VerifiedBytes -Path (Join-Path $SourceDir $file.Name) -Expect $file
    $target = Join-Path $DestDir $file.Name
    $targetDir = Split-Path -Parent $target
    if (-not (Test-Path $targetDir)) { New-Item -ItemType Directory -Path $targetDir -Force | Out-Null }
    [System.IO.File]::WriteAllBytes($target, $bytes)
    Write-Host "  ok $($file.Name)"
}

Write-Host ""
Write-Host "Recognition payload ready in $DestDir"
Write-Host "Raw total: 196,215,086 bytes across $($files.Count) files."
