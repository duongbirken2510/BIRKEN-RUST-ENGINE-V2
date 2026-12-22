/**
 * Pure Node.js Zero-Dependency Multi-Size Icon Generator (.PNG + Windows .ICO)
 * Generates crisp Birken Rust Engine V2 3D-styled squircle icons for Tauri v2 & Web Stage.
 */
import fs from 'node:fs';
import path from 'node:path';
import zlib from 'node:zlib';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(__dirname, '..');

function crc32(buf) {
  let crc = 0xffffffff;
  for (let i = 0; i < buf.length; i++) {
    crc ^= buf[i];
    for (let j = 0; j < 8; j++) {
      crc = (crc >>> 1) ^ (crc & 1 ? 0xedb88320 : 0);
    }
  }
  return (crc ^ 0xffffffff) >>> 0;
}

function pngChunk(type, data) {
  const typeBuf = Buffer.from(type, 'ascii');
  const lenBuf = Buffer.alloc(4);
  lenBuf.writeUInt32BE(data.length, 0);
  const crcBuf = Buffer.alloc(4);
  crcBuf.writeUInt32BE(crc32(Buffer.concat([typeBuf, data])), 0);
  return Buffer.concat([lenBuf, typeBuf, data, crcBuf]);
}

function encodeRgbaToPng(width, height, rgba) {
  const raw = Buffer.alloc((width * 4 + 1) * height);
  for (let y = 0; y < height; y++) {
    const rowOff = y * (width * 4 + 1);
    raw[rowOff] = 0; // filter: None
    rgba.copy(raw, rowOff + 1, y * width * 4, (y + 1) * width * 4);
  }
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 6; // RGBA
  ihdr[10] = 0;
  ihdr[11] = 0;
  ihdr[12] = 0;

  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    pngChunk('IHDR', ihdr),
    pngChunk('IDAT', zlib.deflateSync(raw, { level: 9 })),
    pngChunk('IEND', Buffer.alloc(0)),
  ]);
}

function clamp01(v) {
  return v < 0 ? 0 : v > 1 ? 1 : v;
}

function renderBirkenRustIcon(size) {
  const buf = Buffer.alloc(size * size * 4);
  const half = size / 2;
  const radius = size * 0.23;
  const innerHalf = half - size * 0.05;

  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      const px = x + 0.5 - half;
      const py = y + 0.5 - half;
      const qx = Math.max(0, Math.abs(px) - (innerHalf - radius));
      const qy = Math.max(0, Math.abs(py) - (innerHalf - radius));
      const dist = Math.hypot(qx, qy) - radius;

      const idx = (y * size + x) * 4;
      const alpha = clamp01(0.5 - dist);
      if (alpha <= 0) continue;

      const nx = (x / size);
      const ny = (y / size);

      // Rich deep-obsidian -> burnt-orange Rust metallic gradient
      let r = Math.round(18 + 225 * Math.pow(1 - ny * 0.72, 1.4) * (0.35 + 0.65 * nx));
      let g = Math.round(22 + 95 * (1 - ny) + 42 * nx);
      let b = Math.round(38 + 48 * ny);

      // Subtle glossy rim border
      const rim = clamp01(1 - Math.abs(dist + size * 0.018) / (size * 0.024));
      r = Math.min(255, Math.round(r + rim * 75));
      g = Math.min(255, Math.round(g + rim * 55));
      b = Math.min(255, Math.round(b + rim * 30));

      // Central stylized Lightning/Gear "R" emblem in bright gold-white
      const cx = (x + 0.5 - half) / (size * 0.5);
      const cy = (y + 0.5 - half) / (size * 0.5);
      const ringD = Math.hypot(cx, cy);
      const angle = Math.atan2(cy, cx);
      const gearTeeth = 0.055 * Math.cos(angle * 8);
      const isGearRing = ringD >= 0.44 + gearTeeth * 0.3 && ringD <= 0.64 + gearTeeth;
      const isBolt =
        (cy >= -0.34 && cy <= 0.04 && cx >= -0.14 - cy * 0.45 && cx <= 0.16 - cy * 0.35) ||
        (cy >= -0.04 && cy <= 0.36 && cx >= -0.16 - cy * 0.35 && cx <= 0.15 - cy * 0.45);

      if (isGearRing || isBolt) {
        r = isBolt ? 255 : 253;
        g = isBolt ? 248 : 210;
        b = isBolt ? 230 : 120;
      }

      buf[idx] = r;
      buf[idx + 1] = g;
      buf[idx + 2] = b;
      buf[idx + 3] = Math.round(alpha * 255);
    }
  }
  return encodeRgbaToPng(size, size, buf);
}

function buildIcoFromPngs(entries) {
  const header = Buffer.alloc(6);
  header.writeUInt16LE(0, 0);
  header.writeUInt16LE(1, 2); // ICO
  header.writeUInt16LE(entries.length, 4);

  const dirEntries = [];
  let offset = 6 + entries.length * 16;
  for (const e of entries) {
    const d = Buffer.alloc(16);
    d[0] = e.size >= 256 ? 0 : e.size;
    d[1] = e.size >= 256 ? 0 : e.size;
    d[2] = 0;
    d[3] = 0;
    d.writeUInt16LE(1, 4);
    d.writeUInt16LE(32, 6);
    d.writeUInt32LE(e.png.length, 8);
    d.writeUInt32LE(offset, 12);
    dirEntries.push(d);
    offset += e.png.length;
  }

  return Buffer.concat([header, ...dirEntries, ...entries.map((e) => e.png)]);
}

const iconsDir = path.join(ROOT, 'src-tauri', 'icons');
const publicAssetsDir = path.join(ROOT, 'public', 'assets');
const distDir = path.join(ROOT, 'dist');
fs.mkdirSync(iconsDir, { recursive: true });
fs.mkdirSync(publicAssetsDir, { recursive: true });
fs.mkdirSync(distDir, { recursive: true });

const png16 = renderBirkenRustIcon(16);
const png32 = renderBirkenRustIcon(32);
const png48 = renderBirkenRustIcon(48);
const png64 = renderBirkenRustIcon(64);
const png128 = renderBirkenRustIcon(128);
const png256 = renderBirkenRustIcon(256);

fs.writeFileSync(path.join(iconsDir, '32x32.png'), png32);
fs.writeFileSync(path.join(iconsDir, '128x128.png'), png128);
fs.writeFileSync(path.join(iconsDir, '128x128@2x.png'), png256);
fs.writeFileSync(path.join(iconsDir, 'icon.png'), png256);
fs.writeFileSync(path.join(publicAssetsDir, 'app-icon.png'), png256);

const ico = buildIcoFromPngs([
  { size: 16, png: png16 },
  { size: 32, png: png32 },
  { size: 48, png: png48 },
  { size: 64, png: png64 },
  { size: 256, png: png256 },
]);
fs.writeFileSync(path.join(iconsDir, 'icon.ico'), ico);
console.log('[Icons] Generated Tauri icons & multi-size icon.ico (' + ico.length + ' bytes)');
