#!/usr/bin/env node
// Renders the brand SVG masters into the icon carriers the app and installer ship.
// No external tools: the SVG subset the masters use (filled paths, rounded rects, circles and a
// linear gradient) is rasterized here, and the PNG/ICO containers are written directly.
//
// Regenerate with: node brand/build.mjs

import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { deflateSync } from "node:zlib";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const ICON_SIZES = [16, 24, 32, 48, 64, 128, 256];

// ---------------------------------------------------------------------------------------------
// SVG reading: the small filled-shape subset the masters use.
// ---------------------------------------------------------------------------------------------

function attr(tag, name) {
  const match = new RegExp(`${name}="([^"]*)"`).exec(tag);
  return match ? match[1] : null;
}

function parseColor(value) {
  const hex = value.trim();
  if (!/^#[0-9a-fA-F]{6}$/.test(hex)) {
    throw new Error(`unsupported colour: ${value}`);
  }
  return [
    parseInt(hex.slice(1, 3), 16),
    parseInt(hex.slice(3, 5), 16),
    parseInt(hex.slice(5, 7), 16),
  ];
}

function flattenQuadratic(p0, c, p1, steps = 20) {
  const points = [];
  for (let i = 1; i <= steps; i += 1) {
    const t = i / steps;
    const u = 1 - t;
    points.push([
      u * u * p0[0] + 2 * u * t * c[0] + t * t * p1[0],
      u * u * p0[1] + 2 * u * t * c[1] + t * t * p1[1],
    ]);
  }
  return points;
}

function flattenCubic(p0, c1, c2, p1, steps = 28) {
  const points = [];
  for (let i = 1; i <= steps; i += 1) {
    const t = i / steps;
    const u = 1 - t;
    points.push([
      u * u * u * p0[0] + 3 * u * u * t * c1[0] + 3 * u * t * t * c2[0] + t * t * t * p1[0],
      u * u * u * p0[1] + 3 * u * u * t * c1[1] + 3 * u * t * t * c2[1] + t * t * t * p1[1],
    ]);
  }
  return points;
}

function parsePath(d) {
  const tokens = d.match(/[a-zA-Z]|-?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?/g) ?? [];
  const subpaths = [];
  let subpath = [];
  let current = [0, 0];
  let start = [0, 0];
  let command = null;
  let index = 0;
  const number = () => {
    const value = Number(tokens[index]);
    if (!Number.isFinite(value)) throw new Error(`bad number in path: ${tokens[index]}`);
    index += 1;
    return value;
  };
  const pair = (relative) => {
    const x = number();
    const y = number();
    return relative ? [current[0] + x, current[1] + y] : [x, y];
  };
  while (index < tokens.length) {
    const token = tokens[index];
    if (/[a-zA-Z]/.test(token)) {
      command = token;
      index += 1;
      if (command === "Z" || command === "z") {
        current = start;
        if (subpath.length > 1) subpaths.push(subpath);
        subpath = [];
        command = null;
      }
      continue;
    }
    if (!command) throw new Error("path data without a command");
    const relative = command === command.toLowerCase();
    const upper = command.toUpperCase();
    if (upper === "M") {
      const point = pair(relative);
      if (subpath.length > 1) subpaths.push(subpath);
      subpath = [point];
      current = point;
      start = point;
      command = relative ? "l" : "L";
    } else if (upper === "L") {
      const point = pair(relative);
      subpath.push(point);
      current = point;
    } else if (upper === "H") {
      const x = number();
      current = [relative ? current[0] + x : x, current[1]];
      subpath.push(current);
    } else if (upper === "V") {
      const y = number();
      current = [current[0], relative ? current[1] + y : y];
      subpath.push(current);
    } else if (upper === "Q") {
      const control = pair(relative);
      const end = pair(relative);
      subpath.push(...flattenQuadratic(current, control, end));
      current = end;
    } else if (upper === "C") {
      const c1 = pair(relative);
      const c2 = pair(relative);
      const end = pair(relative);
      subpath.push(...flattenCubic(current, c1, c2, end));
      current = end;
    } else {
      throw new Error(`unsupported path command: ${command}`);
    }
  }
  if (subpath.length > 1) subpaths.push(subpath);
  return subpaths;
}

function roundedRectSubpath(x, y, width, height, radius) {
  const rx = Math.min(radius, width / 2, height / 2);
  const ry = rx;
  const points = [];
  const corner = (cx, cy, fromX, fromY, toX, toY) =>
    flattenQuadratic([fromX, fromY], [cx, cy], [toX, toY], 12);
  const push = (list) => points.push(...list);
  points.push([x + rx, y]);
  points.push([x + width - rx, y]);
  push(corner(x + width, y, x + width - rx, y, x + width, y + ry));
  points.push([x + width, y + height - ry]);
  push(corner(x + width, y + height, x + width, y + height - ry, x + width - rx, y + height));
  points.push([x + rx, y + height]);
  push(corner(x, y + height, x + rx, y + height, x, y + height - ry));
  points.push([x, y + ry]);
  push(corner(x, y, x, y + ry, x + rx, y));
  return points;
}

function circleSubpath(cx, cy, r, steps = 72) {
  const points = [];
  for (let i = 0; i < steps; i += 1) {
    const angle = (i / steps) * Math.PI * 2;
    points.push([cx + Math.cos(angle) * r, cy + Math.sin(angle) * r]);
  }
  return points;
}

function decodeXml(text) {
  return text
    .replace(/&amp;/g, "&")
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, '"')
    .replace(/&apos;/g, "'");
}

// A compact 5x7 fallback font used only when the build script rasterizes the lockup's SVG
// `<text>` into the installer bitmaps. The SVG master itself stays real text so the browser
// renders the system UI font in Settings -> About.
const GLYPH_COLUMNS = 5;
const GLYPH_ROWS = 7;
const FONT_5X7 = {
  " ": [".....", ".....", ".....", ".....", ".....", ".....", "....."],
  "·": [".....", ".....", ".....", "..#..", ".....", ".....", "....."],
  A: [".###.", "#...#", "#...#", "#####", "#...#", "#...#", "#...#"],
  D: ["####.", "#...#", "#...#", "#...#", "#...#", "#...#", "####."],
  E: ["#####", "#....", "#....", "####.", "#....", "#....", "#####"],
  M: ["#...#", "##.##", "#.#.#", "#.#.#", "#...#", "#...#", "#...#"],
  P: ["####.", "#...#", "#...#", "####.", "#....", "#....", "#...."],
  a: [".....", ".....", ".###.", "....#", ".####", "#...#", ".####"],
  c: [".....", ".....", ".####", "#....", "#....", "#....", ".####"],
  d: ["....#", "....#", ".####", "#...#", "#...#", "#...#", ".####"],
  e: [".....", ".....", ".###.", "#...#", "#####", "#....", ".###."],
  g: [".....", ".....", ".####", "#...#", "#...#", ".####", "....#"],
  i: ["..#..", ".....", ".##..", "..#..", "..#..", "..#..", ".###."],
  m: [".....", ".....", "##.#.", "#.#.#", "#.#.#", "#.#.#", "#.#.#"],
  n: [".....", ".....", "####.", "#...#", "#...#", "#...#", "#...#"],
  o: [".....", ".....", ".###.", "#...#", "#...#", "#...#", ".###."],
  r: [".....", ".....", "#.###", "##...", "#....", "#....", "#...."],
  s: [".....", ".....", ".####", "#....", ".###.", "....#", "####."],
  t: ["..#..", "..#..", "#####", "..#..", "..#..", "..#..", "...##"],
  u: [".....", ".....", "#...#", "#...#", "#...#", "#...#", ".####"],
};

function parseSvgText(text, source) {
  const svgTag = /<svg\b[^>]*>/i.exec(text)?.[0];
  if (!svgTag) throw new Error(`${source}: no <svg> root`);
  const width = Number(attr(svgTag, "width"));
  const height = Number(attr(svgTag, "height"));
  const viewBox = (attr(svgTag, "viewBox") ?? `0 0 ${width} ${height}`)
    .split(/[\s,]+/)
    .map(Number);
  const [vx, vy, vw, vh] = viewBox;

  const gradients = new Map();
  for (const match of text.matchAll(/<linearGradient\b([^>]*)>([\s\S]*?)<\/linearGradient>/g)) {
    const body = match[2];
    const stops = [];
    for (const stop of body.matchAll(/<stop\b([^>]*)\/?>/g)) {
      const tag = stop[1];
      const rawOffset = attr(tag, "offset") ?? "0";
      const offset = rawOffset.endsWith("%")
        ? Number(rawOffset.slice(0, -1)) / 100
        : Number(rawOffset);
      stops.push({ offset, color: parseColor(attr(tag, "stop-color") ?? "#000000") });
    }
    const tag = match[1];
    gradients.set(attr(tag, "id"), {
      x1: Number(attr(tag, "x1") ?? 0),
      y1: Number(attr(tag, "y1") ?? 0),
      x2: Number(attr(tag, "x2") ?? vw),
      y2: Number(attr(tag, "y2") ?? 0),
      stops,
    });
  }

  const shapes = [];
  const withoutComments = text.replace(/<!--[\s\S]*?-->/g, "");
  const withoutDefs = withoutComments.replace(/<defs>[\s\S]*?<\/defs>/g, "");
  for (const match of withoutDefs.matchAll(/<(rect|circle|path)\b([^>]*?)\/?>/g)) {
    const kind = match[1];
    const tag = match[2];
    const fillAttr = attr(tag, "fill") ?? "#000000";
    if (fillAttr === "none") continue;
    let subpaths;
    if (kind === "rect") {
      const x = Number(attr(tag, "x") ?? 0);
      const y = Number(attr(tag, "y") ?? 0);
      const w = Number(attr(tag, "width") ?? 0);
      const h = Number(attr(tag, "height") ?? 0);
      const rx = Number(attr(tag, "rx") ?? 0);
      subpaths = [roundedRectSubpath(x, y, w, h, rx)];
    } else if (kind === "circle") {
      const cx = Number(attr(tag, "cx") ?? 0);
      const cy = Number(attr(tag, "cy") ?? 0);
      const r = Number(attr(tag, "r") ?? 0);
      subpaths = [circleSubpath(cx, cy, r)];
    } else {
      subpaths = parsePath(attr(tag, "d") ?? "");
    }
    let fill;
    const url = /^url\(#([^)]+)\)$/.exec(fillAttr);
    if (url) {
      const gradient = gradients.get(url[1]);
      if (!gradient) throw new Error(`${source}: unknown gradient #${url[1]}`);
      fill = { gradient };
    } else {
      fill = { color: parseColor(fillAttr) };
    }
    shapes.push({ subpaths, fill });
  }
  const texts = [];
  for (const match of withoutDefs.matchAll(/<text\b([^>]*)>([\s\S]*?)<\/text>/g)) {
    const tag = match[1];
    const body = match[2];
    const x = Number(attr(tag, "x") ?? 0);
    const y = Number(attr(tag, "y") ?? 0);
    const size = Number(attr(tag, "font-size") ?? 16);
    const weightAttr = attr(tag, "font-weight") ?? "400";
    const weight = weightAttr === "bold" ? 700 : Number(weightAttr) || 400;
    const fill = attr(tag, "fill") ?? "#000000";
    const spans = [];
    const tspanMatches = [...body.matchAll(/<tspan\b([^>]*)>([\s\S]*?)<\/tspan>/g)];
    if (tspanMatches.length > 0) {
      for (const span of tspanMatches) {
        spans.push({
          text: decodeXml(span[2].replace(/<[^>]*>/g, "")),
          fill: attr(span[1], "fill") ?? fill,
        });
      }
    } else {
      spans.push({ text: decodeXml(body.replace(/<[^>]*>/g, "")), fill });
    }
    texts.push({ x, y, size, weight, fill, spans });
  }
  return { width, height, viewBox: [vx, vy, vw, vh], shapes, texts };
}

function parseSvg(path) {
  return parseSvgText(readFileSync(path, "utf8"), path);
}

// ---------------------------------------------------------------------------------------------
// Rasterizer: 4x4 supersampled scanline fill with straight-edge flattening.
// ---------------------------------------------------------------------------------------------

function gradientColor(gradient, userX, userY) {
  const dx = gradient.x2 - gradient.x1;
  const dy = gradient.y2 - gradient.y1;
  const lengthSq = dx * dx + dy * dy || 1;
  let t = ((userX - gradient.x1) * dx + (userY - gradient.y1) * dy) / lengthSq;
  t = Math.max(0, Math.min(1, t));
  const stops = gradient.stops;
  if (stops.length === 0) return [0, 0, 0];
  if (t <= stops[0].offset) return stops[0].color;
  for (let i = 1; i < stops.length; i += 1) {
    if (t <= stops[i].offset) {
      const a = stops[i - 1];
      const b = stops[i];
      const span = b.offset - a.offset || 1;
      const k = (t - a.offset) / span;
      return [
        Math.round(a.color[0] + (b.color[0] - a.color[0]) * k),
        Math.round(a.color[1] + (b.color[1] - a.color[1]) * k),
        Math.round(a.color[2] + (b.color[2] - a.color[2]) * k),
      ];
    }
  }
  return stops[stops.length - 1].color;
}

const SUPERSAMPLE = 4;

function createSurface(width, height) {
  const ss = SUPERSAMPLE;
  return {
    ss,
    width,
    height,
    w: width * ss,
    h: height * ss,
    data: new Uint8ClampedArray(width * ss * height * ss * 4),
  };
}

function fillSurface(surface, color) {
  const { data } = surface;
  for (let i = 0; i < data.length; i += 4) {
    data[i] = color[0];
    data[i + 1] = color[1];
    data[i + 2] = color[2];
    data[i + 3] = 255;
  }
}

function paintSvg(surface, svg, rect) {
  const { ss, w: surfaceW, h: surfaceH, data } = surface;
  const [vx, vy, vw, vh] = svg.viewBox;
  const scaleX = (rect.w * ss) / vw;
  const scaleY = (rect.h * ss) / vh;
  const originX = rect.x * ss;
  const originY = rect.y * ss;
  const mapX = (userX) => originX + (userX - vx) * scaleX;
  const mapY = (userY) => originY + (userY - vy) * scaleY;
  const write = (px, py, color) => {
    if (px < 0 || py < 0 || px >= surfaceW || py >= surfaceH) return;
    const offset = (py * surfaceW + px) * 4;
    data[offset] = color[0];
    data[offset + 1] = color[1];
    data[offset + 2] = color[2];
    data[offset + 3] = 255;
  };

  for (const shape of svg.shapes) {
    const edges = [];
    let minY = Infinity;
    let maxY = -Infinity;
    for (const subpath of shape.subpaths) {
      for (let i = 0; i < subpath.length; i += 1) {
        const a = subpath[i];
        const b = subpath[(i + 1) % subpath.length];
        const x0 = mapX(a[0]);
        const y0 = mapY(a[1]);
        const x1 = mapX(b[0]);
        const y1 = mapY(b[1]);
        if (y0 === y1) continue;
        edges.push([x0, y0, x1, y1]);
        minY = Math.min(minY, y0, y1);
        maxY = Math.max(maxY, y0, y1);
      }
    }
    if (edges.length === 0) continue;
    const fromY = Math.max(0, Math.floor(minY));
    const toY = Math.min(surfaceH - 1, Math.ceil(maxY));
    for (let py = fromY; py <= toY; py += 1) {
      const y = py + 0.5;
      const crossings = [];
      for (const [x0, y0, x1, y1] of edges) {
        if ((y0 <= y && y1 > y) || (y1 <= y && y0 > y)) {
          crossings.push(x0 + ((y - y0) * (x1 - x0)) / (y1 - y0));
        }
      }
      if (crossings.length < 2) continue;
      crossings.sort((a, b) => a - b);
      for (let i = 0; i + 1 < crossings.length; i += 2) {
        const fromX = Math.max(0, Math.ceil(crossings[i] - 0.5));
        const toX = Math.min(surfaceW - 1, Math.floor(crossings[i + 1] - 0.5));
        for (let px = fromX; px <= toX; px += 1) {
          let color;
          if (shape.fill.gradient) {
            color = gradientColor(
              shape.fill.gradient,
              vx + (px + 0.5 - originX) / scaleX,
              vy + (py + 0.5 - originY) / scaleY,
            );
          } else {
            color = shape.fill.color;
          }
          write(px, py, color);
        }
      }
    }
  }

  for (const text of svg.texts ?? []) {
    const sizeSurface = text.size * scaleY;
    const cellW = sizeSurface * 0.104;
    const cellH = sizeSurface / GLYPH_ROWS;
    const topSurface = mapY(text.y - text.size);
    let cursor = text.x;
    for (const span of text.spans) {
      const color = parseColor(span.fill);
      for (const ch of span.text) {
        const glyph = FONT_5X7[ch] ?? FONT_5X7[" "];
        for (let row = 0; row < GLYPH_ROWS; row += 1) {
          const line = glyph[row];
          for (let col = 0; col < GLYPH_COLUMNS; col += 1) {
            if (line[col] !== "#") continue;
            const left = mapX(cursor) + col * cellW;
            const top = topSurface + row * cellH;
            const fromX = Math.max(0, Math.floor(left));
            const toX = Math.min(surfaceW, Math.ceil(left + cellW));
            const fromY = Math.max(0, Math.floor(top));
            const toY = Math.min(surfaceH, Math.ceil(top + cellH));
            for (let py = fromY; py < toY; py += 1) {
              for (let px = fromX; px < toX; px += 1) {
                write(px, py, color);
              }
            }
          }
        }
        cursor += text.size * 0.62;
      }
    }
  }
}

function downsample(surface) {
  const { ss, width, height, w: surfaceW, data } = surface;
  const out = Buffer.alloc(width * height * 4);
  const samples = ss * ss;
  for (let y = 0; y < height; y += 1) {
    for (let x = 0; x < width; x += 1) {
      let sumR = 0;
      let sumG = 0;
      let sumB = 0;
      let sumA = 0;
      for (let dy = 0; dy < ss; dy += 1) {
        for (let dx = 0; dx < ss; dx += 1) {
          const offset = ((y * ss + dy) * surfaceW + (x * ss + dx)) * 4;
          const alpha = data[offset + 3];
          sumR += data[offset] * alpha;
          sumG += data[offset + 1] * alpha;
          sumB += data[offset + 2] * alpha;
          sumA += alpha;
        }
      }
      const outOffset = (y * width + x) * 4;
      out[outOffset] = sumA ? Math.round(sumR / sumA) : 0;
      out[outOffset + 1] = sumA ? Math.round(sumG / sumA) : 0;
      out[outOffset + 2] = sumA ? Math.round(sumB / sumA) : 0;
      out[outOffset + 3] = Math.round(sumA / samples);
    }
  }
  return out;
}

function renderSvg(svg, width, height) {
  const surface = createSurface(width, height);
  paintSvg(surface, svg, { x: 0, y: 0, w: width, h: height });
  return downsample(surface);
}

function rasterize(svg, size) {
  return renderSvg(svg, size, size);
}

// ---------------------------------------------------------------------------------------------
// PNG and ICO writers.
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
  for (const part of parts) {
    for (let i = 0; i < part.length; i += 1) {
      c = CRC_TABLE[(c ^ part[i]) & 0xff] ^ (c >>> 8);
    }
  }
  return (c ^ 0xffffffff) >>> 0;
}

function pngChunk(type, data) {
  const length = Buffer.alloc(4);
  length.writeUInt32BE(data.length, 0);
  const typeBytes = Buffer.from(type, "ascii");
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(typeBytes, data), 0);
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
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8;
  ihdr[9] = 6;
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    pngChunk("IHDR", ihdr),
    pngChunk("IDAT", deflateSync(raw)),
    pngChunk("IEND", Buffer.alloc(0)),
  ]);
}

function encodeDib(size, rgba) {
  const header = Buffer.alloc(40);
  const maskStride = Math.ceil(size / 32) * 4;
  const maskSize = maskStride * size;
  const pixelSize = size * size * 4;
  header.writeUInt32LE(40, 0);
  header.writeInt32LE(size, 4);
  header.writeInt32LE(size * 2, 8);
  header.writeUInt16LE(1, 12);
  header.writeUInt16LE(32, 14);
  header.writeUInt32LE(0, 16);
  header.writeUInt32LE(pixelSize + maskSize, 20);
  const pixels = Buffer.alloc(pixelSize);
  for (let y = 0; y < size; y += 1) {
    const srcRow = size - 1 - y;
    for (let x = 0; x < size; x += 1) {
      const from = (srcRow * size + x) * 4;
      const to = (y * size + x) * 4;
      pixels[to] = rgba[from + 2];
      pixels[to + 1] = rgba[from + 1];
      pixels[to + 2] = rgba[from];
      pixels[to + 3] = rgba[from + 3];
    }
  }
  return Buffer.concat([header, pixels, Buffer.alloc(maskSize)]);
}

function encodeIco(images) {
  const sorted = [...images].sort((a, b) => a.size - b.size);
  const payloads = sorted.map(({ size, rgba }) =>
    size >= 256 ? encodePng(size, size, rgba) : encodeDib(size, rgba),
  );
  const header = Buffer.alloc(6);
  header.writeUInt16LE(0, 0);
  header.writeUInt16LE(1, 2);
  header.writeUInt16LE(sorted.length, 4);
  const directory = Buffer.alloc(16 * sorted.length);
  let offset = 6 + directory.length;
  sorted.forEach(({ size }, index) => {
    const base = index * 16;
    directory[base] = size >= 256 ? 0 : size;
    directory[base + 1] = size >= 256 ? 0 : size;
    directory[base + 2] = 0;
    directory[base + 3] = 0;
    directory.writeUInt16LE(1, base + 4);
    directory.writeUInt16LE(32, base + 6);
    directory.writeUInt32LE(payloads[index].length, base + 8);
    directory.writeUInt32LE(offset, base + 12);
    offset += payloads[index].length;
  });
  return Buffer.concat([header, directory, ...payloads]);
}

function encodeBmp(width, height, rgba) {
  const stride = (width * 3 + 3) & ~3;
  const pixelSize = stride * height;
  const file = Buffer.alloc(54 + pixelSize);
  file.write("BM", 0, 2, "ascii");
  file.writeUInt32LE(54 + pixelSize, 2);
  file.writeUInt32LE(0, 6);
  file.writeUInt32LE(54, 10);
  file.writeUInt32LE(40, 14);
  file.writeInt32LE(width, 18);
  file.writeInt32LE(height, 22);
  file.writeUInt16LE(1, 26);
  file.writeUInt16LE(24, 28);
  file.writeUInt32LE(0, 30);
  file.writeUInt32LE(pixelSize, 34);
  file.writeInt32LE(2835, 38);
  file.writeInt32LE(2835, 42);
  file.writeUInt32LE(0, 46);
  file.writeUInt32LE(0, 50);
  for (let y = 0; y < height; y += 1) {
    const srcRow = height - 1 - y;
    const rowStart = 54 + y * stride;
    for (let x = 0; x < width; x += 1) {
      const from = (srcRow * width + x) * 4;
      const to = rowStart + x * 3;
      file[to] = rgba[from + 2];
      file[to + 1] = rgba[from + 1];
      file[to + 2] = rgba[from];
    }
  }
  return file;
}

// ---------------------------------------------------------------------------------------------
// Build every carrier.
// ---------------------------------------------------------------------------------------------

function icoFrom(svg) {
  return encodeIco(ICON_SIZES.map((size) => ({ size, rgba: rasterize(svg, size) })));
}

const mark = parseSvg(join(ROOT, "brand/docupro-mark.svg"));
const pdfFile = parseSvg(join(ROOT, "brand/docupro-pdf-file.svg"));
const lockup = parseSvg(join(ROOT, "brand/docupro-lockup.svg"));
const sidebarBackground = parseSvgText(
  `<svg xmlns="http://www.w3.org/2000/svg" width="164" height="314" viewBox="0 0 164 314">
    <defs>
      <linearGradient id="panel" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="0" y2="314">
        <stop offset="0" stop-color="#0F5BD8"/>
        <stop offset="1" stop-color="#0040B8"/>
      </linearGradient>
    </defs>
    <rect x="0" y="0" width="164" height="314" fill="url(#panel)"/>
    <rect x="6" y="120" width="152" height="74" rx="16" fill="#FFFFFF"/>
  </svg>`,
  "installer-sidebar",
);
const iconsDir = join(ROOT, "src-tauri/icons");
mkdirSync(iconsDir, { recursive: true });

writeFileSync(join(iconsDir, "icon.png"), encodePng(512, 512, rasterize(mark, 512)));
writeFileSync(join(iconsDir, "icon.ico"), icoFrom(mark));
writeFileSync(join(iconsDir, "pdf-file.png"), encodePng(256, 256, rasterize(pdfFile, 256)));
writeFileSync(join(iconsDir, "pdf-file.ico"), icoFrom(pdfFile));

const headerSurface = createSurface(150, 57);
fillSurface(headerSurface, [255, 255, 255]);
paintSvg(headerSurface, mark, { x: 50, y: 4, w: 49, h: 49 });
writeFileSync(
  join(iconsDir, "installer-header.bmp"),
  encodeBmp(150, 57, downsample(headerSurface)),
);

const sidebarSurface = createSurface(164, 314);
paintSvg(sidebarSurface, sidebarBackground, { x: 0, y: 0, w: 164, h: 314 });
paintSvg(sidebarSurface, lockup, { x: 10, y: 134.5, w: 144, h: 45 });
writeFileSync(
  join(iconsDir, "installer-sidebar.bmp"),
  encodeBmp(164, 314, downsample(sidebarSurface)),
);

console.log(
  `wrote icon.ico (${ICON_SIZES.join("/")}), icon.png (512), ` +
    "pdf-file.ico, pdf-file.png (256), installer-header.bmp (150x57), " +
    "installer-sidebar.bmp (164x314)",
);
