// PNG decode, PNG encode and the pixel rule of row K-01, with no dependency but `node:zlib`.
//
// The rule of the checklist: two pictures pass when at most 0.1 percent of their pixels differ by
// more than 48 in any channel. `comparePixels` counts those pixels. `diffPicture` draws them in
// red over a faded copy of the first picture, for a person who looks at a failed cell.

import zlib from "node:zlib";

const SIGNATURE = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);

export const THRESHOLD = 48;

// Samples per pixel of each colour type of PNG.
const CHANNELS = { 0: 1, 2: 3, 3: 1, 4: 2, 6: 4 };

function paeth(a, b, c) {
  const p = a + b - c;
  const pa = Math.abs(p - a);
  const pb = Math.abs(p - b);
  const pc = Math.abs(p - c);
  if (pa <= pb && pa <= pc) return a;
  return pb <= pc ? b : c;
}

// A PNG of 8 bits per sample and no interlacing, which is what the browsers write. Gives
// { width, height, data } with `data` as RGBA bytes.
export function decodePng(buffer) {
  if (buffer.length < 8 || !buffer.subarray(0, 8).equals(SIGNATURE)) throw new Error("not a PNG");
  let at = 8;
  let header = null;
  let palette = null;
  let alphaOfPalette = null;
  const parts = [];
  while (at + 8 <= buffer.length) {
    const size = buffer.readUInt32BE(at);
    const type = buffer.toString("latin1", at + 4, at + 8);
    const body = buffer.subarray(at + 8, at + 8 + size);
    at += 12 + size;
    if (type === "IHDR") {
      header = { width: body.readUInt32BE(0), height: body.readUInt32BE(4), depth: body[8], color: body[9], interlace: body[12] };
    } else if (type === "PLTE") {
      palette = body;
    } else if (type === "tRNS") {
      alphaOfPalette = body;
    } else if (type === "IDAT") {
      parts.push(body);
    } else if (type === "IEND") {
      break;
    }
  }
  if (!header) throw new Error("PNG without a header");
  const { width, height, depth, color, interlace } = header;
  if (depth !== 8 || interlace !== 0 || !(color in CHANNELS)) {
    throw new Error(`unsupported PNG: depth ${depth}, colour type ${color}, interlace ${interlace}`);
  }
  const channels = CHANNELS[color];
  const row = width * channels;
  const raw = zlib.inflateSync(Buffer.concat(parts));
  if (raw.length < (row + 1) * height) throw new Error("PNG data is too short");
  const plain = Buffer.alloc(row * height);
  for (let y = 0; y < height; y += 1) {
    const filter = raw[y * (row + 1)];
    const source = y * (row + 1) + 1;
    const target = y * row;
    for (let x = 0; x < row; x += 1) {
      const left = x >= channels ? plain[target + x - channels] : 0;
      const up = y > 0 ? plain[target - row + x] : 0;
      const upLeft = y > 0 && x >= channels ? plain[target - row + x - channels] : 0;
      let value = raw[source + x];
      if (filter === 1) value += left;
      else if (filter === 2) value += up;
      else if (filter === 3) value += (left + up) >> 1;
      else if (filter === 4) value += paeth(left, up, upLeft);
      else if (filter !== 0) throw new Error(`PNG filter ${filter}`);
      plain[target + x] = value & 0xff;
    }
  }
  const data = new Uint8Array(width * height * 4);
  for (let i = 0; i < width * height; i += 1) {
    const from = i * channels;
    const to = i * 4;
    if (color === 6) {
      data.set(plain.subarray(from, from + 4), to);
    } else if (color === 2) {
      data[to] = plain[from];
      data[to + 1] = plain[from + 1];
      data[to + 2] = plain[from + 2];
      data[to + 3] = 255;
    } else if (color === 0 || color === 4) {
      data[to] = data[to + 1] = data[to + 2] = plain[from];
      data[to + 3] = color === 4 ? plain[from + 1] : 255;
    } else {
      const index = plain[from];
      data[to] = palette[index * 3];
      data[to + 1] = palette[index * 3 + 1];
      data[to + 2] = palette[index * 3 + 2];
      data[to + 3] = alphaOfPalette && index < alphaOfPalette.length ? alphaOfPalette[index] : 255;
    }
  }
  return { width, height, data };
}

function chunk(type, body) {
  const head = Buffer.alloc(8);
  head.writeUInt32BE(body.length, 0);
  head.write(type, 4, "latin1");
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(zlib.crc32(Buffer.concat([head.subarray(4), body])) >>> 0, 0);
  return Buffer.concat([head, body, crc]);
}

// RGBA bytes to a PNG.
export function encodePng({ width, height, data }) {
  const row = width * 4;
  const raw = Buffer.alloc((row + 1) * height);
  for (let y = 0; y < height; y += 1) {
    raw[y * (row + 1)] = 0;
    Buffer.from(data.buffer, data.byteOffset + y * row, row).copy(raw, y * (row + 1) + 1);
  }
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  header[8] = 8;
  header[9] = 6;
  return Buffer.concat([SIGNATURE, chunk("IHDR", header), chunk("IDAT", zlib.deflateSync(raw, { level: 6 })), chunk("IEND", Buffer.alloc(0))]);
}

// Count the pixels of two pictures of one size that differ by more than `threshold` in any channel.
// Pictures of two sizes do not compare: the answer says so.
export function comparePixels(left, right, threshold = THRESHOLD) {
  if (left.width !== right.width || left.height !== right.height) {
    return { sameSize: false, left: [left.width, left.height], right: [right.width, right.height], ratio: 1, over: null, pixels: null, box: null };
  }
  const pixels = left.width * left.height;
  let over = 0;
  let minX = left.width;
  let minY = left.height;
  let maxX = -1;
  let maxY = -1;
  for (let i = 0; i < left.data.length; i += 4) {
    const worst = Math.max(
      Math.abs(left.data[i] - right.data[i]),
      Math.abs(left.data[i + 1] - right.data[i + 1]),
      Math.abs(left.data[i + 2] - right.data[i + 2]),
      Math.abs(left.data[i + 3] - right.data[i + 3]),
    );
    if (worst > threshold) {
      over += 1;
      const at = i / 4;
      const x = at % left.width;
      const y = Math.floor(at / left.width);
      if (x < minX) minX = x;
      if (x > maxX) maxX = x;
      if (y < minY) minY = y;
      if (y > maxY) maxY = y;
    }
  }
  return { sameSize: true, pixels, over, ratio: over / pixels, box: over ? [minX, minY, maxX, maxY] : null };
}

// The rule of K-01 on the answer of `comparePixels`: at most one pixel in a thousand may be over
// the threshold. Whole numbers keep the edge exact (1152 of 1,152,000 pixels pass).
export const failsRule = (compare) => !compare.sameSize || compare.over * 1000 > compare.pixels;

// The first picture, faded, with the pixels over the threshold in red.
export function diffPicture(left, right, threshold = THRESHOLD) {
  const width = Math.min(left.width, right.width);
  const height = Math.min(left.height, right.height);
  const data = new Uint8Array(width * height * 4);
  for (let y = 0; y < height; y += 1) {
    for (let x = 0; x < width; x += 1) {
      const a = (y * left.width + x) * 4;
      const b = (y * right.width + x) * 4;
      const to = (y * width + x) * 4;
      const worst = Math.max(
        Math.abs(left.data[a] - right.data[b]),
        Math.abs(left.data[a + 1] - right.data[b + 1]),
        Math.abs(left.data[a + 2] - right.data[b + 2]),
        Math.abs(left.data[a + 3] - right.data[b + 3]),
      );
      if (worst > threshold) {
        data[to] = 255;
        data[to + 1] = 0;
        data[to + 2] = 0;
      } else {
        data[to] = 255 - (255 - left.data[a]) * 0.25;
        data[to + 1] = 255 - (255 - left.data[a + 1]) * 0.25;
        data[to + 2] = 255 - (255 - left.data[a + 2]) * 0.25;
      }
      data[to + 3] = 255;
    }
  }
  return encodePng({ width, height, data });
}
