#!/usr/bin/env node
// Renders the brand PNG masters into the icon carriers the app and installer ship.
//
// The masters in this directory are the operator's brand art (the app tile and the horizontal
// lockup), committed as PNG. This script resamples them with a Lanczos-3 filter in premultiplied
// alpha space — so every small size is a true downscale of the art, never a redrawn approximation
// — and writes the PNG/ICO/BMP containers directly. The `.pdf` file-type icon is a small SVG
// master of its own (a plain page with a PDF label); it is rasterized here too.
//
// No external tools: run with `node brand/build.mjs`.

import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { deflateSync, inflateSync } from "node:zlib";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const ICON_SIZES = [16, 24, 32, 48, 64, 128, 256];

// ---------------------------------------------------------------------------------------------
// PNG reading: an 8-bit RGBA (or RGB) non-interlaced PNG, the form PIL writes for the masters.
// ---------------------------------------------------------------------------------------------

function readPng(path) {
  const bytes = readFileSync(path);
  if (bytes.readUInt32BE(0) !== 0x89504e47 || bytes.readUInt32BE(4) !== 0x0d0a1a0a) {
    throw new Error(`${path} is not a PNG`);
  }
  let width = 0;
  let height = 0;
  let colorType = 0;
  let bitDepth = 0;
  const idat = [];
  let offset = 8;
  while (offset < bytes.length) {
    const length = bytes.readUInt32BE(offset);
    const type = bytes.toString("ascii", offset + 4, offset + 8);
    const data = bytes.subarray(offset + 8, offset + 8 + length);
    if (type === "IHDR") {
      width = data.readUInt32BE(0);
      height = data.readUInt32BE(4);
      bitDepth = data[8];
      colorType = data[9];
      if (data[12] !== 0) throw new Error(`${path}: interlaced PNGs are not supported`);
    } else if (type === "IDAT") {
      idat.push(data);
    } else if (type === "IEND") {
      break;
    }
    offset += 12 + length;
  }
  if (bitDepth !== 8 || (colorType !== 6 && colorType !== 2)) {
    throw new Error(`${path}: only 8-bit RGB/RGBA PNGs are supported (got depth ${bitDepth}, type ${colorType})`);
  }
  const channels = colorType === 6 ? 4 : 3;
  const raw = inflateSync(Buffer.concat(idat));
  const stride = width * channels;
  const rgba = Buffer.alloc(width * height * 4);
  let prev = Buffer.alloc(stride);
  for (let y = 0; y < height; y += 1) {
    const filter = raw[y * (stride + 1)];
    const line = Buffer.from(raw.subarray(y * (stride + 1) + 1, y * (stride + 1) + 1 + stride));
    for (let i = 0; i < stride; i += 1) {
      const left = i >= channels ? line[i - channels] : 0;
      const up = prev[i];
      const upLeft = i >= channels ? prev[i - channels] : 0;
      switch (filter) {
        case 0: break;
        case 1: line[i] = (line[i] + left) & 0xff; break;
        case 2: line[i] = (line[i] + up) & 0xff; break;
        case 3: line[i] = (line[i] + ((left + up) >> 1)) & 0xff; break;
        case 4: {
          const p = left + up - upLeft;
          const pa = Math.abs(p - left), pb = Math.abs(p - up), pc = Math.abs(p - upLeft);
          line[i] = (line[i] + (pa <= pb && pa <= pc ? left : pb <= pc ? up : upLeft)) & 0xff;
          break;
        }
        default: throw new Error(`${path}: unknown PNG filter ${filter}`);
      }
    }
    for (let x = 0; x < width; x += 1) {
      const from = x * channels;
      const to = (y * width + x) * 4;
      rgba[to] = line[from];
      rgba[to + 1] = line[from + 1];
      rgba[to + 2] = line[from + 2];
      rgba[to + 3] = channels === 4 ? line[from + 3] : 255;
    }
    prev = line;
  }
  return { width, height, rgba };
}

// ---------------------------------------------------------------------------------------------
// Area-average resampling in premultiplied alpha space.
//
// An area (box) filter has no negative lobes, so it cannot ring: a Lanczos filter here produced
// magenta/cyan fringes around every high-contrast edge (the wordmark, the tile's page edge) when
// the premultiplied result was un-premultiplied, and those showed up in every small icon.
// Each destination pixel is the exact area-weighted average of the source pixels it covers.
// ---------------------------------------------------------------------------------------------

function resample(src, dstWidth, dstHeight) {
  const { width: sw, height: sh, rgba: s } = src;
  const scaleX = sw / dstWidth;
  const scaleY = sh / dstHeight;

  // Horizontal pass: sw x sh -> dstWidth x sh, premultiplied.
  const tmp = new Float64Array(dstWidth * sh * 4);
  for (let y = 0; y < sh; y += 1) {
    for (let dx = 0; dx < dstWidth; dx += 1) {
      const x0 = dx * scaleX;
      const x1 = (dx + 1) * scaleX;
      const sx0 = Math.max(0, Math.floor(x0));
      const sx1 = Math.min(sw - 1, Math.ceil(x1) - 1);
      let sum = 0, r = 0, g = 0, b = 0, a = 0;
      for (let sx = sx0; sx <= sx1; sx += 1) {
        const w = Math.min(x1, sx + 1) - Math.max(x0, sx);
        if (w <= 0) continue;
        const o = (y * sw + sx) * 4;
        const alpha = s[o + 3] / 255;
        r += s[o] * alpha * w;
        g += s[o + 1] * alpha * w;
        b += s[o + 2] * alpha * w;
        a += alpha * w;
        sum += w;
      }
      const t = (y * dstWidth + dx) * 4;
      tmp[t] = sum ? r / sum : 0;
      tmp[t + 1] = sum ? g / sum : 0;
      tmp[t + 2] = sum ? b / sum : 0;
      tmp[t + 3] = sum ? a / sum : 0;
    }
  }

  // Vertical pass: dstWidth x sh -> dstWidth x dstHeight, then un-premultiply.
  const out = Buffer.alloc(dstWidth * dstHeight * 4);
  for (let dy = 0; dy < dstHeight; dy += 1) {
    const y0 = dy * scaleY;
    const y1 = (dy + 1) * scaleY;
    const sy0 = Math.max(0, Math.floor(y0));
    const sy1 = Math.min(sh - 1, Math.ceil(y1) - 1);
    for (let dx = 0; dx < dstWidth; dx += 1) {
      let sum = 0, r = 0, g = 0, b = 0, a = 0;
      for (let sy = sy0; sy <= sy1; sy += 1) {
        const w = Math.min(y1, sy + 1) - Math.max(y0, sy);
        if (w <= 0) continue;
        const t = (sy * dstWidth + dx) * 4;
        r += tmp[t] * w;
        g += tmp[t + 1] * w;
        b += tmp[t + 2] * w;
        a += tmp[t + 3] * w;
        sum += w;
      }
      const alpha = sum ? a / sum : 0;
      const o = (dy * dstWidth + dx) * 4;
      if (alpha > 1 / 510) {
        // Un-premultiply and clamp to the gamut: the average of colours is a colour, and a
        // premultiplied average cannot exceed its own alpha.
        out[o] = Math.min(255, Math.round(r / sum / alpha));
        out[o + 1] = Math.min(255, Math.round(g / sum / alpha));
        out[o + 2] = Math.min(255, Math.round(b / sum / alpha));
        out[o + 3] = Math.min(255, Math.round(alpha * 255));
      } else {
        // Fully transparent: no colour at all, or a decoder that ignores alpha gets a white halo.
        out[o] = 0;
        out[o + 1] = 0;
        out[o + 2] = 0;
        out[o + 3] = 0;
      }
    }
  }
  return out;
}

// ---------------------------------------------------------------------------------------------
// PNG, ICO and BMP writers.
// ---------------------------------------------------------------------------------------------

const CRC_TABLE = (() => {
  const table = new Uint32Array(256);
  for (let n = 0; n < 256; n += 1) {
    let c = n;
    for (let k = 0; k < 8; k += 1) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    table[n] = c >>> 0;
  }
  return table;
})();

function crc32(...parts) {
  let c = 0xffffffff;
  for (const part of parts) for (let i = 0; i < part.length; i += 1) c = CRC_TABLE[(c ^ part[i]) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

function pngChunk(type, data) {
  const length = Buffer.alloc(4); length.writeUInt32BE(data.length, 0);
  const typeBytes = Buffer.from(type, "ascii");
  const crc = Buffer.alloc(4); crc.writeUInt32BE(crc32(typeBytes, data), 0);
  return Buffer.concat([length, typeBytes, data, crc]);
}

function encodePng(width, height, rgba) {
  const stride = width * 4;
  const raw = Buffer.alloc((stride + 1) * height);
  for (let y = 0; y < height; y += 1) {
    raw[y * (stride + 1)] = 0;
    rgba.copy(raw, y * (stride + 1) + 1, y * stride, (y + 1) * stride);
  }
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0); ihdr.writeUInt32BE(height, 4); ihdr[8] = 8; ihdr[9] = 6;
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    pngChunk("IHDR", ihdr), pngChunk("IDAT", deflateSync(raw)), pngChunk("IEND", Buffer.alloc(0)),
  ]);
}

function encodeDib(size, rgba) {
  const header = Buffer.alloc(40);
  const maskStride = Math.ceil(size / 32) * 4;
  const maskSize = maskStride * size;
  const pixelSize = size * size * 4;
  header.writeUInt32LE(40, 0); header.writeInt32LE(size, 4); header.writeInt32LE(size * 2, 8);
  header.writeUInt16LE(1, 12); header.writeUInt16LE(32, 14); header.writeUInt32LE(0, 16);
  header.writeUInt32LE(pixelSize + maskSize, 20);
  const pixels = Buffer.alloc(pixelSize);
  const mask = Buffer.alloc(maskSize);
  for (let y = 0; y < size; y += 1) {
    const srcRow = size - 1 - y;
    for (let x = 0; x < size; x += 1) {
      const from = (srcRow * size + x) * 4, to = (y * size + x) * 4;
      pixels[to] = rgba[from + 2]; pixels[to + 1] = rgba[from + 1]; pixels[to + 2] = rgba[from]; pixels[to + 3] = rgba[from + 3];
      // The AND mask mirrors the alpha channel (bit 1 = transparent) so a decoder that reads
      // the mask instead of alpha still gets the rounded corners, never a square tile.
      if (rgba[from + 3] < 128) mask[y * maskStride + (x >> 3)] |= 0x80 >> (x & 7);
    }
  }
  return Buffer.concat([header, pixels, mask]);
}

function encodeIco(images) {
  const sorted = [...images].sort((a, b) => a.size - b.size);
  const payloads = sorted.map(({ size, rgba }) => (size >= 256 ? encodePng(size, size, rgba) : encodeDib(size, rgba)));
  const header = Buffer.alloc(6);
  header.writeUInt16LE(0, 0); header.writeUInt16LE(1, 2); header.writeUInt16LE(sorted.length, 4);
  const directory = Buffer.alloc(16 * sorted.length);
  let offset = 6 + directory.length;
  sorted.forEach(({ size }, index) => {
    const base = index * 16;
    directory[base] = size >= 256 ? 0 : size;
    directory[base + 1] = size >= 256 ? 0 : size;
    directory[base + 2] = 0; directory[base + 3] = 0;
    directory.writeUInt16LE(1, base + 4); directory.writeUInt16LE(32, base + 6);
    directory.writeUInt32LE(payloads[index].length, base + 8); directory.writeUInt32LE(offset, base + 12);
    offset += payloads[index].length;
  });
  return Buffer.concat([header, directory, ...payloads]);
}

function encodeBmp(width, height, rgba) {
  const stride = (width * 3 + 3) & ~3;
  const pixelSize = stride * height;
  const file = Buffer.alloc(54 + pixelSize);
  file.write("BM", 0, 2, "ascii"); file.writeUInt32LE(54 + pixelSize, 2); file.writeUInt32LE(0, 6);
  file.writeUInt32LE(54, 10); file.writeUInt32LE(40, 14);
  file.writeInt32LE(width, 18); file.writeInt32LE(height, 22);
  file.writeUInt16LE(1, 26); file.writeUInt16LE(24, 28); file.writeUInt32LE(0, 30);
  file.writeUInt32LE(pixelSize, 34); file.writeInt32LE(2835, 38); file.writeInt32LE(2835, 42);
  for (let y = 0; y < height; y += 1) {
    const srcRow = height - 1 - y;
    const rowStart = 54 + y * stride;
    for (let x = 0; x < width; x += 1) {
      const from = (srcRow * width + x) * 4, to = rowStart + x * 3;
      file[to] = rgba[from + 2]; file[to + 1] = rgba[from + 1]; file[to + 2] = rgba[from];
    }
  }
  return file;
}

// Composite an RGBA sprite (premultiplied handling not needed: straight alpha) onto an RGB canvas.
function blit(canvas, canvasW, canvasH, sprite, spriteW, spriteH, x0, y0) {
  for (let y = 0; y < spriteH; y += 1) {
    for (let x = 0; x < spriteW; x += 1) {
      const dx = x0 + x, dy = y0 + y;
      if (dx < 0 || dy < 0 || dx >= canvasW || dy >= canvasH) continue;
      const s = (y * spriteW + x) * 4;
      const a = sprite[s + 3] / 255;
      if (a === 0) continue;
      const d = (dy * canvasW + dx) * 4;
      canvas[d] = Math.round(sprite[s] * a + canvas[d] * (1 - a));
      canvas[d + 1] = Math.round(sprite[s + 1] * a + canvas[d + 1] * (1 - a));
      canvas[d + 2] = Math.round(sprite[s + 2] * a + canvas[d + 2] * (1 - a));
      canvas[d + 3] = 255;
    }
  }
}

// ---------------------------------------------------------------------------------------------
// Build every carrier.
// ---------------------------------------------------------------------------------------------

const tile = readPng(join(ROOT, "brand/docupro-mark.png"));
const iconsDir = join(ROOT, "src-tauri/icons");
mkdirSync(iconsDir, { recursive: true });

// icon.png: the tile at 512 (square: the master is 392x409, so resample to square 512x512 by
// fitting the tile into the square canvas at its own aspect, centred — the master's tile is
// near-square and keeps its proportions).
function squareFit(src, size) {
  if (src.width >= size && src.height >= size) {
    const aspect = src.width / src.height;
    const fitW = aspect >= 1 ? size : Math.round(size * aspect);
    const fitH = aspect >= 1 ? Math.round(size / aspect) : size;
    const sprite = resample(src, fitW, fitH);
    const canvas = Buffer.alloc(size * size * 4);
    const ox = Math.round((size - fitW) / 2), oy = Math.round((size - fitH) / 2);
    for (let y = 0; y < fitH; y += 1) {
      for (let x = 0; x < fitW; x += 1) {
        const s = (y * fitW + x) * 4, d = ((oy + y) * size + (ox + x)) * 4;
        canvas[d] = sprite[s]; canvas[d + 1] = sprite[s + 1]; canvas[d + 2] = sprite[s + 2]; canvas[d + 3] = sprite[s + 3];
      }
    }
    return canvas;
  }
  // Smaller than the master: place it at 1:1, centred — never upscale the art.
  const canvas = Buffer.alloc(size * size * 4);
  const ox = Math.round((size - src.width) / 2), oy = Math.round((size - src.height) / 2);
  for (let y = 0; y < src.height; y += 1) {
    for (let x = 0; x < src.width; x += 1) {
      const s = (y * src.width + x) * 4, d = ((oy + y) * size + (ox + x)) * 4;
      if (x + ox < 0 || y + oy < 0 || x + ox >= size || y + oy >= size) continue;
      canvas[d] = src.rgba[s]; canvas[d + 1] = src.rgba[s + 1]; canvas[d + 2] = src.rgba[s + 2]; canvas[d + 3] = src.rgba[s + 3];
    }
  }
  return canvas;
}

writeFileSync(join(iconsDir, "icon.png"), encodePng(512, 512, squareFit(tile, 512)));
writeFileSync(join(iconsDir, "icon.ico"), encodeIco(ICON_SIZES.map((size) => ({ size, rgba: squareFit(tile, size) }))));

// pdf-file icon: the 256 px master is a plain page with a PDF label in the brand blue
// (brand/docupro-pdf-file.svg was rasterized to brand/docupro-pdf-file.png); every size is a
// true downscale of that master.
const pdfFile = readPng(join(ROOT, "brand/docupro-pdf-file.png"));
writeFileSync(join(iconsDir, "pdf-file.png"), encodePng(256, 256, squareFit(pdfFile, 256)));
writeFileSync(join(iconsDir, "pdf-file.ico"), encodeIco(ICON_SIZES.map((size) => ({ size, rgba: squareFit(pdfFile, size) }))));

// NSIS MUI2 scales its header and sidebar bitmap controls to the monitor DPI (MUI_*_BITMAP_STRETCH
// defaults to "FitControl"): a 1x bitmap is stretched with GDI at 150-200% scaling and looks
// pixelated. Drawing the art at 4x the 96-DPI size lets FitControl downsample instead.
const S = 4;

// installer header: white 600x228 (4x 150x57) with the tile centred (196x196)
const headerW = 150 * S, headerH = 57 * S, headerTile = 49 * S;
const header = Buffer.alloc(headerW * headerH * 4, 255);
blit(header, headerW, headerH, squareFit(tile, headerTile), headerTile, headerTile, 50 * S, 4 * S);
writeFileSync(join(iconsDir, "installer-header.bmp"), encodeBmp(headerW, headerH, header));

// installer sidebar: a brand-blue gradient panel 656x1256 (4x 164x314) with the lockup in a white card
const sideW = 164 * S, sideH = 314 * S;
const sidebar = Buffer.alloc(sideW * sideH * 4);
for (let y = 0; y < sideH; y += 1) {
  const t = y / (sideH - 1);
  const r = Math.round(15 + (0 - 15) * t), g = Math.round(91 + (64 - 91) * t), b = Math.round(216 + (184 - 216) * t);
  for (let x = 0; x < sideW; x += 1) {
    const o = (y * sideW + x) * 4;
    sidebar[o] = r; sidebar[o + 1] = g; sidebar[o + 2] = b; sidebar[o + 3] = 255;
  }
}
// rounded white card 608x240 at (24,480)
const cardX = 6 * S, cardY = 120 * S, cardW = 152 * S, cardH = 60 * S, cardR = 14 * S;
for (let y = cardY; y < cardY + cardH; y += 1) {
  for (let x = cardX; x < cardX + cardW; x += 1) {
    const rx = Math.min(x - cardX, cardX + cardW - 1 - x), ry = Math.min(y - cardY, cardY + cardH - 1 - y);
    const inside = rx >= cardR || ry >= cardR || (cardR - rx) ** 2 + (cardR - ry) ** 2 <= cardR * cardR;
    if (!inside) continue;
    const o = (y * sideW + x) * 4;
    sidebar[o] = 255; sidebar[o + 1] = 255; sidebar[o + 2] = 255; sidebar[o + 3] = 255;
  }
}
// the lockup fills the card (576 wide)
const lockup = readPng(join(ROOT, "brand/docupro-lockup.png"));
const lockW = 144 * S, lockH = Math.round((lockW * lockup.height) / lockup.width);
const lockSprite = resample(lockup, lockW, lockH);
blit(sidebar, sideW, sideH, lockSprite, lockW, lockH, Math.round(cardX + (cardW - lockW) / 2), Math.round(cardY + (cardH - lockH) / 2));
writeFileSync(join(iconsDir, "installer-sidebar.bmp"), encodeBmp(sideW, sideH, sidebar));

console.log(
  `wrote icon.ico (${ICON_SIZES.join("/")}), icon.png (512), pdf-file.ico, pdf-file.png (256), ` +
    "installer-header.bmp (600x228), installer-sidebar.bmp (656x1256) from the brand PNG masters",
);
