# DocuPro brand assets

The shipped icons are generated from the vector masters in this directory:

- `docupro-mark.svg` — the brand tile (rounded blue gradient, white document, pen nib, orange swash)
- `docupro-pdf-file.svg` — the plain page + PDF label used for `.pdf` files
- `docupro-lockup.svg` — the horizontal lockup (mark + wordmark + tagline), rendered into
  the installer sidebar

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
  horizontal lockup)

The script has no external dependencies: it rasterizes the filled vector subset the masters use
and writes the PNG/ICO containers itself, so `node brand/build.mjs` works on any machine with
Node.js. `src-tauri/tests/brand_assets.rs` pins the generated sizes and the ICO table.
