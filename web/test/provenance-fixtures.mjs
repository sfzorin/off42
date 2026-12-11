// Image provenance fixtures for smoke.mjs (the wasm export) and images-ui.mjs (the IMG42 badge and Info section).
// The C2PA files in fixtures/provenance/ are copies of rust/crates/img42-core/tests/fixtures/provenance/ (signed with
// the official c2pa SDK and a throwaway test CA; see generate.rs.txt there). The unsigned cases are built here the same
// way as the engine's own tests (img42-core/src/provenance/tests.rs): metadata blocks added to a plain picture.
import { readFileSync } from 'node:fs';
import { crc32, deflateSync } from 'node:zlib';

const dir = new URL('./fixtures/provenance/', import.meta.url);
/** One of the copied C2PA fixtures. */
export const c2pa = (name) => readFileSync(new URL(name, dir));

const u16be = (n) => Buffer.from([n >> 8, n & 255]);
const u32be = (n) => { const b = Buffer.alloc(4); b.writeUInt32BE(n); return b; };

/** The 24×16 C2PA JPEG without its APP1–APP15 segments: a picture with no provenance at all. */
export function plainJpeg() {
  const src = c2pa('c2pa-ai-es256.jpg');
  const parts = [src.subarray(0, 2)];
  let at = 2;
  while (at < src.length && src[at] === 0xff && src[at + 1] !== 0xda) {
    const marker = src[at + 1];
    const end = at + 2 + src.readUInt16BE(at + 2);
    if (marker < 0xe1 || marker > 0xef) parts.push(src.subarray(at, end));
    at = end;
  }
  parts.push(src.subarray(at));
  return Buffer.concat(parts);
}

/** A JPEG with the given marker segments right after SOI. */
export function jpegWith(segments) {
  const base = plainJpeg();
  return Buffer.concat([base.subarray(0, 2), ...segments.flatMap(([marker, data]) => [Buffer.from([0xff, marker]), u16be(data.length + 2), data]),
    base.subarray(2)]);
}

const chunk = (kind, data) => Buffer.concat([u32be(data.length), Buffer.from(kind, 'latin1'), data,
  u32be(crc32(Buffer.concat([Buffer.from(kind, 'latin1'), data])))]);

/** A 24×16 RGB PNG gradient with the given chunks right after IHDR. */
export function pngWith(chunks = []) {
  const w = 24, h = 16;
  const raw = Buffer.alloc((w * 3 + 1) * h);
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) raw.set([x * 10, y * 15, 90], y * (w * 3 + 1) + 1 + x * 3);
  const ihdr = Buffer.concat([u32be(w), u32be(h), Buffer.from([8, 2, 0, 0, 0])]);
  return Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), chunk('IHDR', ihdr),
    ...chunks.map(([kind, data]) => chunk(kind, data)), chunk('IDAT', deflateSync(raw)), chunk('IEND', Buffer.alloc(0))]);
}

export const textChunk = (keyword, text) => ['tEXt', Buffer.concat([Buffer.from(keyword, 'latin1'), Buffer.from([0]), Buffer.from(text, 'latin1')])];

export const xmpPacket = (body) => '<?xpacket begin="﻿" id="W5M0MpCehiHzreSzNTczkc9d"?><x:xmpmeta xmlns:x="adobe:ns:meta/">'
  + `<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">${body}</rdf:RDF></x:xmpmeta><?xpacket end="w"?>`;
export const xmpApp1 = (packet) => [0xe1, Buffer.concat([Buffer.from('http://ns.adobe.com/xap/1.0/\0', 'latin1'), Buffer.from(packet, 'utf8')])];

/**
 * EXIF APP1 (little-endian TIFF): IFD0 holds `primary` and a pointer to the Exif IFD holding `exif`. Entries are
 * [tag, 'ascii', text] or [tag, 'rational', numerator, denominator].
 */
export function exifApp1(primary, exif) {
  const ifds = [[...primary, [0x8769, 'pointer']].sort((a, b) => a[0] - b[0]), [...exif].sort((a, b) => a[0] - b[0])];
  const ifdSize = (entries) => 2 + entries.length * 12 + 4;
  const ifdAt = [8, 8 + ifdSize(ifds[0])];
  let dataAt = ifdAt[1] + ifdSize(ifds[1]);
  const data = [];
  const tiff = Buffer.alloc(dataAt);
  tiff.write('II', 0, 'latin1');
  tiff.writeUInt16LE(42, 2);
  tiff.writeUInt32LE(8, 4);
  ifds.forEach((entries, n) => {
    let at = ifdAt[n];
    tiff.writeUInt16LE(entries.length, at);
    at += 2;
    for (const [tag, type, a, b] of entries) {
      tiff.writeUInt16LE(tag, at);
      if (type === 'pointer') {
        tiff.writeUInt16LE(4, at + 2); tiff.writeUInt32LE(1, at + 4); tiff.writeUInt32LE(ifdAt[1], at + 8);
      } else {
        const bytes = type === 'ascii' ? Buffer.from(`${a}\0`, 'latin1') : Buffer.concat([u32le(a), u32le(b)]);
        tiff.writeUInt16LE(type === 'ascii' ? 2 : 5, at + 2);
        tiff.writeUInt32LE(type === 'ascii' ? bytes.length : 1, at + 4);
        if (bytes.length <= 4) bytes.copy(tiff, at + 8);
        else { tiff.writeUInt32LE(dataAt, at + 8); data.push(bytes); dataAt += bytes.length + (bytes.length & 1); if (bytes.length & 1) data.push(Buffer.alloc(1)); }
      }
      at += 12;
    }
    tiff.writeUInt32LE(0, at);
  });
  return [0xe1, Buffer.concat([Buffer.from('Exif\0\0', 'latin1'), tiff, ...data])];
}
const u32le = (n) => { const b = Buffer.alloc(4); b.writeUInt32LE(n); return b; };

/** Flips one bit near the end of a JPEG's entropy-coded data (outside every C2PA exclusion), as the engine's tests do. */
export function tamperJpegPixels(bytes) {
  const out = Buffer.from(bytes);
  const at = out.length - 6;
  if (out.indexOf(Buffer.from([0xff, 0xda])) + 20 >= at || out[at] === 0xff) throw new Error('not a tamperable JPEG');
  out[at] ^= 0x01;
  return out;
}

/** The same bytes with the first `from` replaced by `to` (same length): an assertion edited after signing. */
export function replaceOnce(bytes, from, to) {
  const out = Buffer.from(bytes);
  const at = out.indexOf(Buffer.from(from, 'latin1'));
  if (at < 0 || from.length !== to.length) throw new Error(`${from} not found`);
  out.write(to, at, 'latin1');
  return out;
}

export const SD_PARAMETERS = 'a lighthouse at dusk, oil painting, "dramatic" sky\n'
  + 'Negative prompt: blurry, lowres\n'
  + 'Steps: 30, Sampler: DPM++ 2M, Schedule type: Karras, CFG scale: 7, Seed: 1234567890, Size: 512x768, '
  + 'Model hash: 6ce0161689, Model: v1-5-pruned-emaonly, Version: v1.10.1';

/** The scenarios named in the provenance brief, as files the web editor opens. */
export function provenanceFixtures() {
  const iptc = xmpPacket('<rdf:Description rdf:about="" xmlns:Iptc4xmpExt="http://iptc.org/std/Iptc4xmpExt/2008-02-29/" '
    + 'xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmlns:photoshop="http://ns.adobe.com/photoshop/1.0/" '
    + 'Iptc4xmpExt:DigitalSourceType="http://cv.iptc.org/newscodes/digitalsourcetype/trainedAlgorithmicMedia" '
    + 'xmp:CreatorTool="Example Image Model" xmp:CreateDate="2026-10-02T08:00:00Z" photoshop:Credit="Made with Example AI"/>');
  return {
    aiC2pa: { name: 'c2pa-ai.jpg', bytes: c2pa('c2pa-ai-es256.jpg') },
    aiC2paPng: { name: 'c2pa-ai.png', bytes: c2pa('c2pa-ai-es256.png') },
    aiC2paWebp: { name: 'c2pa-ai.webp', bytes: c2pa('c2pa-ai-ps256.webp') },
    aiEdit: { name: 'c2pa-ai-edit.jpg', bytes: c2pa('c2pa-ai-edit-es256.jpg') },
    capture: { name: 'c2pa-capture.jpg', bytes: c2pa('c2pa-capture-es256.jpg') },
    tampered: { name: 'c2pa-ai-tampered.jpg', bytes: tamperJpegPixels(c2pa('c2pa-ai-es256.jpg')) },
    tamperedAssertion: { name: 'c2pa-ai-assertion.jpg', bytes: replaceOnce(c2pa('c2pa-ai-es256.jpg'), 'ExampleDiffusion', 'ExampleDiffusioN') },
    iptc: { name: 'iptc-ai.jpg', bytes: jpegWith([xmpApp1(iptc)]) },
    stableDiffusion: { name: 'stable-diffusion.png', bytes: pngWith([textChunk('parameters', SD_PARAMETERS)]) },
    camera: { name: 'camera.jpg', bytes: jpegWith([exifApp1(
      [[0x010f, 'ascii', 'Canon'], [0x0110, 'ascii', 'Canon EOS R6']],
      [[0x829a, 'rational', 1, 250], [0x829d, 'rational', 28, 10], [0x9003, 'ascii', '2026:05:01 09:30:00']])]) },
    plainPng: { name: 'plain.png', bytes: pngWith() },
    plainJpeg: { name: 'plain.jpg', bytes: plainJpeg() },
  };
}
