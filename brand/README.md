# DocuPro brand assets

The shipped icons are generated from the brand art in this directory — the operator's masters,
kept as PNG so the carriers are true downscales of the art and never a redrawn approximation:

- `docupro-mark.png` — the brand tile (blue rounded tile, white page, pen nib, orange swash),
  392×409 RGBA, masked to a clean rounded tile
- `docupro-lockup.png` — the horizontal lockup (tile + navy "Docu" / brand-blue "Pro" wordmark
  + "Edit · Annotate · Manage Documents"), 965×280 RGBA
- `docupro-pdf-file.png` — the `.pdf` file-type master (a plain page with a PDF label in the
  brand blue), 256×256 RGBA, rasterized from `docupro-pdf-file.svg` (the vector source)

Run the build script to regenerate every carrier:

    node brand/build.mjs

It writes:

- `src-tauri/icons/icon.ico` — the brand tile at 16/24/32/48/64/128/256 px (app, taskbar,
  installer and uninstaller icon)
- `src-tauri/icons/icon.png` — the brand tile at 512×512 RGBA
- `src-tauri/icons/pdf-file.ico` — the `.pdf` file-type icon (16–256 px), shipped to
  `$INSTDIR\icons\pdf-file.ico` on Windows and registered per-user by `installer-hooks.nsh`
- `src-tauri/icons/pdf-file.png` — the `.pdf` file-type icon at 256×256 RGBA
- `src-tauri/icons/installer-header.bmp` — the NSIS header image (150×57, the brand tile)
- `src-tauri/icons/installer-sidebar.bmp` — the NSIS welcome/finish brand image (164×314, the
  horizontal lockup in a white card)

The script has no external dependencies: it resamples the PNG masters with an area-average filter
in premultiplied alpha space (no ringing, so every small size keeps the art's true colours and a
clean edge) and writes the PNG/ICO/BMP containers itself. `node brand/build.mjs` works on any machine with Node.js.

The in-app mark (`src/components/BrandMark.tsx`) and the About lockup
(`src/components/BrandLockup.tsx`) embed the same art as PNG data URIs, so the app shows the
operator's artwork rather than a redraw. `src-tauri/tests/brand_assets.rs` pins the generated
sizes, the ICO table and the installer art.
