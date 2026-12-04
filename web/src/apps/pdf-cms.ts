// Certificate signing for the web PDF editor without native crypto: reads a PKCS#12 (.p12/.pfx) file and builds a
// detached CMS SignedData over the PDF's signed byte ranges with WebCrypto. PBES2 (PBKDF2 + AES/3DES) and the legacy
// PKCS#12 schemes (SHA-1 key derivation with 3DES or RC2, as macOS Keychain and older OpenSSL exports use) are
// supported; DES and RC2 are implemented here because WebCrypto has neither. Keys: RSA (PKCS#1 v1.5) and ECDSA
// P-256/P-384/P-521, digests SHA-256. No DOM dependencies, so the module also runs in Node for tests.

// MARK: - DER

export type Node = { tag: number; start: number; header: number; length: number; bytes: Uint8Array; children?: Node[] };

export function parseDer(bytes: Uint8Array, start = 0, end = bytes.length): Node[] {
  const out: Node[] = [];
  let at = start;
  while (at < end) {
    const tag = bytes[at];
    let length = bytes[at + 1];
    let header = 2;
    if (length & 0x80) {
      const n = length & 0x7f;
      if (n === 0 || n > 4) throw new Error('Unsupported DER length');
      length = 0;
      for (let i = 0; i < n; i++) length = length * 256 + bytes[at + 2 + i];
      header += n;
    }
    if (at + header + length > end) throw new Error('Truncated DER');
    const node: Node = { tag, start: at, header, length, bytes: bytes.subarray(at, at + header + length) };
    if (tag & 0x20) node.children = parseDer(bytes, at + header, at + header + length);
    out.push(node);
    at += header + length;
  }
  return out;
}
export const content = (n: Node) => n.bytes.subarray(n.header);
/** The bytes of an OCTET STRING, joining the pieces of a constructed (BER) one. */
function octets(n: Node): Uint8Array {
  if (!n.children) return content(n);
  return concat(...n.children.map(octets));
}
export function oid(n: Node): string {
  const b = content(n);
  const parts = [Math.floor(b[0] / 40), b[0] % 40];
  let v = 0;
  for (let i = 1; i < b.length; i++) {
    v = v * 128 + (b[i] & 0x7f);
    if (!(b[i] & 0x80)) { parts.push(v); v = 0; }
  }
  return parts.join('.');
}
const intValue = (n: Node) => content(n).reduce((v, b) => v * 256 + b, 0);

export function concat(...parts: Uint8Array[]) {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of parts) { out.set(p, at); at += p.length; }
  return out;
}
function encLength(n: number) {
  if (n < 128) return new Uint8Array([n]);
  const bytes: number[] = [];
  while (n > 0) { bytes.unshift(n & 0xff); n = Math.floor(n / 256); }
  return new Uint8Array([0x80 | bytes.length, ...bytes]);
}
export const tlv = (tag: number, ...body: Uint8Array[]) => { const b = concat(...body); return concat(new Uint8Array([tag]), encLength(b.length), b); };
const seq = (...b: Uint8Array[]) => tlv(0x30, ...b);
const set = (...b: Uint8Array[]) => tlv(0x31, ...b);
const int = (n: number) => tlv(0x02, new Uint8Array([n]));
const octet = (b: Uint8Array) => tlv(0x04, b);
const NULL = new Uint8Array([0x05, 0x00]);
export function encOid(text: string) {
  const p = text.split('.').map(Number);
  const out = [p[0] * 40 + p[1]];
  for (const v of p.slice(2)) {
    const chunk = [v & 0x7f];
    let x = Math.floor(v / 128);
    while (x > 0) { chunk.unshift((x & 0x7f) | 0x80); x = Math.floor(x / 128); }
    out.push(...chunk);
  }
  return tlv(0x06, new Uint8Array(out));
}
/** DER SET OF: elements sorted by their encoding. */
function setOf(items: Uint8Array[]) {
  const sorted = [...items].sort((a, b) => { for (let i = 0; i < Math.min(a.length, b.length); i++) if (a[i] !== b[i]) return a[i] - b[i]; return a.length - b.length; });
  return set(...sorted);
}

const OID = {
  data: '1.2.840.113549.1.7.1', signedData: '1.2.840.113549.1.7.2', encryptedData: '1.2.840.113549.1.7.6',
  keyBag: '1.2.840.113549.1.12.10.1.1', shroudedKeyBag: '1.2.840.113549.1.12.10.1.2', certBag: '1.2.840.113549.1.12.10.1.3',
  x509: '1.2.840.113549.1.9.22.1', localKeyId: '1.2.840.113549.1.9.21',
  pbes2: '1.2.840.113549.1.5.13', pbkdf2: '1.2.840.113549.1.5.12', hmacSha1: '1.2.840.113549.2.7', hmacSha256: '1.2.840.113549.2.9',
  hmacSha384: '1.2.840.113549.2.10', hmacSha512: '1.2.840.113549.2.11',
  aes128: '2.16.840.1.101.3.4.1.2', aes192: '2.16.840.1.101.3.4.1.22', aes256: '2.16.840.1.101.3.4.1.42', desEde3: '1.2.840.113549.3.7',
  pbeSha3Des: '1.2.840.113549.1.12.1.3', pbeSha2Des: '1.2.840.113549.1.12.1.4', pbeShaRc2_128: '1.2.840.113549.1.12.1.5', pbeShaRc2_40: '1.2.840.113549.1.12.1.6',
  rsa: '1.2.840.113549.1.1.1', ec: '1.2.840.10045.2.1', p256: '1.2.840.10045.3.1.7', p384: '1.3.132.0.34', p521: '1.3.132.0.35',
  sha256: '2.16.840.1.101.3.4.2.1', sha256Rsa: '1.2.840.113549.1.1.11', ecdsaSha256: '1.2.840.10045.4.3.2',
  contentType: '1.2.840.113549.1.9.3', messageDigest: '1.2.840.113549.1.9.4', signingTime: '1.2.840.113549.1.9.5',
  signingCertificateV2: '1.2.840.113549.1.9.16.2.47', commonName: '2.5.4.3',
};

// MARK: - DES / 3DES (CBC decryption)

const IP = [58,50,42,34,26,18,10,2,60,52,44,36,28,20,12,4,62,54,46,38,30,22,14,6,64,56,48,40,32,24,16,8,57,49,41,33,25,17,9,1,59,51,43,35,27,19,11,3,61,53,45,37,29,21,13,5,63,55,47,39,31,23,15,7];
const FP = [40,8,48,16,56,24,64,32,39,7,47,15,55,23,63,31,38,6,46,14,54,22,62,30,37,5,45,13,53,21,61,29,36,4,44,12,52,20,60,28,35,3,43,11,51,19,59,27,34,2,42,10,50,18,58,26,33,1,41,9,49,17,57,25];
const E = [32,1,2,3,4,5,4,5,6,7,8,9,8,9,10,11,12,13,12,13,14,15,16,17,16,17,18,19,20,21,20,21,22,23,24,25,24,25,26,27,28,29,28,29,30,31,32,1];
const P = [16,7,20,21,29,12,28,17,1,15,23,26,5,18,31,10,2,8,24,14,32,27,3,9,19,13,30,6,22,11,4,25];
const PC1 = [57,49,41,33,25,17,9,1,58,50,42,34,26,18,10,2,59,51,43,35,27,19,11,3,60,52,44,36,63,55,47,39,31,23,15,7,62,54,46,38,30,22,14,6,61,53,45,37,29,21,13,5,28,20,12,4];
const PC2 = [14,17,11,24,1,5,3,28,15,6,21,10,23,19,12,4,26,8,16,7,27,20,13,2,41,52,31,37,47,55,30,40,51,45,33,48,44,49,39,56,34,53,46,42,50,36,29,32];
const SHIFTS = [1,1,2,2,2,2,2,2,1,2,2,2,2,2,2,1];
const S = [
  [14,4,13,1,2,15,11,8,3,10,6,12,5,9,0,7,0,15,7,4,14,2,13,1,10,6,12,11,9,5,3,8,4,1,14,8,13,6,2,11,15,12,9,7,3,10,5,0,15,12,8,2,4,9,1,7,5,11,3,14,10,0,6,13],
  [15,1,8,14,6,11,3,4,9,7,2,13,12,0,5,10,3,13,4,7,15,2,8,14,12,0,1,10,6,9,11,5,0,14,7,11,10,4,13,1,5,8,12,6,9,3,2,15,13,8,10,1,3,15,4,2,11,6,7,12,0,5,14,9],
  [10,0,9,14,6,3,15,5,1,13,12,7,11,4,2,8,13,7,0,9,3,4,6,10,2,8,5,14,12,11,15,1,13,6,4,9,8,15,3,0,11,1,2,12,5,10,14,7,1,10,13,0,6,9,8,7,4,15,14,3,11,5,2,12],
  [7,13,14,3,0,6,9,10,1,2,8,5,11,12,4,15,13,8,11,5,6,15,0,3,4,7,2,12,1,10,14,9,10,6,9,0,12,11,7,13,15,1,3,14,5,2,8,4,3,15,0,6,10,1,13,8,9,4,5,11,12,7,2,14],
  [2,12,4,1,7,10,11,6,8,5,3,15,13,0,14,9,14,11,2,12,4,7,13,1,5,0,15,10,3,9,8,6,4,2,1,11,10,13,7,8,15,9,12,5,6,3,0,14,11,8,12,7,1,14,2,13,6,15,0,9,10,4,5,3],
  [12,1,10,15,9,2,6,8,0,13,3,4,14,7,5,11,10,15,4,2,7,12,9,5,6,1,13,14,0,11,3,8,9,14,15,5,2,8,12,3,7,0,4,10,1,13,11,6,4,3,2,12,9,5,15,10,11,14,1,7,6,0,8,13],
  [4,11,2,14,15,0,8,13,3,12,9,7,5,10,6,1,13,0,11,7,4,9,1,10,14,3,5,12,2,15,8,6,1,4,11,13,12,3,7,14,10,15,6,8,0,5,9,2,6,11,13,8,1,4,10,7,9,5,0,15,14,2,3,12],
  [13,2,8,4,6,15,11,1,10,9,3,14,5,0,12,7,1,15,13,8,10,3,7,4,12,5,6,11,0,14,9,2,7,11,4,1,9,12,14,2,0,6,10,13,15,3,5,8,2,1,14,7,4,10,8,13,15,12,9,0,3,5,6,11],
];
const bits = (b: Uint8Array) => Array.from({ length: b.length * 8 }, (_, i) => (b[i >> 3] >> (7 - (i & 7))) & 1);
const unbits = (a: number[]) => { const o = new Uint8Array(a.length / 8); a.forEach((v, i) => { o[i >> 3] |= v << (7 - (i & 7)); }); return o; };
const permute = (a: number[], table: number[]) => table.map((p) => a[p - 1]);
function desKeys(key: Uint8Array): number[][] {
  let cd = permute(bits(key), PC1);
  let c = cd.slice(0, 28), d = cd.slice(28);
  return SHIFTS.map((s) => {
    c = [...c.slice(s), ...c.slice(0, s)];
    d = [...d.slice(s), ...d.slice(0, s)];
    cd = [...c, ...d];
    return permute(cd, PC2);
  });
}
function desBlock(block: Uint8Array, keys: number[][], decrypt: boolean): Uint8Array {
  const x = permute(bits(block), IP);
  let l = x.slice(0, 32), r = x.slice(32);
  for (let round = 0; round < 16; round++) {
    const k = keys[decrypt ? 15 - round : round];
    const e = permute(r, E).map((v, i) => v ^ k[i]);
    const out: number[] = [];
    for (let s = 0; s < 8; s++) {
      const b = e.slice(s * 6, s * 6 + 6);
      const v = S[s][(b[0] << 5) | (b[5] << 4) | (b[1] << 3) | (b[2] << 2) | (b[3] << 1) | b[4]];
      out.push((v >> 3) & 1, (v >> 2) & 1, (v >> 1) & 1, v & 1);
    }
    const f = permute(out, P);
    [l, r] = [r, l.map((v, i) => v ^ f[i])];
  }
  return unbits(permute([...r, ...l], FP));
}
export function desEncryptBlock(block: Uint8Array, key: Uint8Array) { return desBlock(block, desKeys(key), false); }
function tripleDesDecryptCbc(data: Uint8Array, key: Uint8Array, iv: Uint8Array) {
  const k = [key.subarray(0, 8), key.subarray(8, 16), key.length >= 24 ? key.subarray(16, 24) : key.subarray(0, 8)].map(desKeys);
  return cbcDecrypt(data, iv, 8, (b) => desBlock(desBlock(desBlock(b, k[2], true), k[1], false), k[0], true));
}
function cbcDecrypt(data: Uint8Array, iv: Uint8Array, size: number, decryptBlock: (b: Uint8Array) => Uint8Array) {
  if (data.length % size) throw new Error('Encrypted data is not block aligned');
  const out = new Uint8Array(data.length);
  let prev = iv;
  for (let at = 0; at < data.length; at += size) {
    const block = data.subarray(at, at + size);
    const plain = decryptBlock(block);
    for (let i = 0; i < size; i++) out[at + i] = plain[i] ^ prev[i];
    prev = block;
  }
  return unpad(out, size);
}
function unpad(out: Uint8Array, size: number) {
  const n = out[out.length - 1];
  if (n < 1 || n > size || out.subarray(out.length - n).some((v) => v !== n)) throw new Error('WRONG_PASSWORD');
  return out.subarray(0, out.length - n);
}

// MARK: - RC2 (RFC 2268, CBC decryption)

const PI = [
  0xd9,0x78,0xf9,0xc4,0x19,0xdd,0xb5,0xed,0x28,0xe9,0xfd,0x79,0x4a,0xa0,0xd8,0x9d,0xc6,0x7e,0x37,0x83,0x2b,0x76,0x53,0x8e,0x62,0x4c,0x64,0x88,0x44,0x8b,0xfb,0xa2,
  0x17,0x9a,0x59,0xf5,0x87,0xb3,0x4f,0x13,0x61,0x45,0x6d,0x8d,0x09,0x81,0x7d,0x32,0xbd,0x8f,0x40,0xeb,0x86,0xb7,0x7b,0x0b,0xf0,0x95,0x21,0x22,0x5c,0x6b,0x4e,0x82,
  0x54,0xd6,0x65,0x93,0xce,0x60,0xb2,0x1c,0x73,0x56,0xc0,0x14,0xa7,0x8c,0xf1,0xdc,0x12,0x75,0xca,0x1f,0x3b,0xbe,0xe4,0xd1,0x42,0x3d,0xd4,0x30,0xa3,0x3c,0xb6,0x26,
  0x6f,0xbf,0x0e,0xda,0x46,0x69,0x07,0x57,0x27,0xf2,0x1d,0x9b,0xbc,0x94,0x43,0x03,0xf8,0x11,0xc7,0xf6,0x90,0xef,0x3e,0xe7,0x06,0xc3,0xd5,0x2f,0xc8,0x66,0x1e,0xd7,
  0x08,0xe8,0xea,0xde,0x80,0x52,0xee,0xf7,0x84,0xaa,0x72,0xac,0x35,0x4d,0x6a,0x2a,0x96,0x1a,0xd2,0x71,0x5a,0x15,0x49,0x74,0x4b,0x9f,0xd0,0x5e,0x04,0x18,0xa4,0xec,
  0xc2,0xe0,0x41,0x6e,0x0f,0x51,0xcb,0xcc,0x24,0x91,0xaf,0x50,0xa1,0xf4,0x70,0x39,0x99,0x7c,0x3a,0x85,0x23,0xb8,0xb4,0x7a,0xfc,0x02,0x36,0x5b,0x25,0x55,0x97,0x31,
  0x2d,0x5d,0xfa,0x98,0xe3,0x8a,0x92,0xae,0x05,0xdf,0x29,0x10,0x67,0x6c,0xba,0xc9,0xd3,0x00,0xe6,0xcf,0xe1,0x9e,0xa8,0x2c,0x63,0x16,0x01,0x3f,0x58,0xe2,0x89,0xa9,
  0x0d,0x38,0x34,0x1b,0xab,0x33,0xff,0xb0,0xbb,0x48,0x0c,0x5f,0xb9,0xb1,0xcd,0x2e,0xc5,0xf3,0xdb,0x47,0xe5,0xa5,0x9c,0x77,0x0a,0xa6,0x20,0x68,0xfe,0x7f,0xc1,0xad,
];
function rc2Keys(key: Uint8Array, effectiveBits: number): Uint16Array {
  const l = new Uint8Array(128);
  l.set(key);
  const t = key.length;
  for (let i = t; i < 128; i++) l[i] = PI[(l[i - 1] + l[i - t]) & 0xff];
  const t8 = Math.ceil(effectiveBits / 8);
  const tm = 0xff % (1 << (8 + effectiveBits - 8 * t8));
  l[128 - t8] = PI[l[128 - t8] & tm];
  for (let i = 127 - t8; i >= 0; i--) l[i] = PI[l[i + 1] ^ l[i + t8]];
  const k = new Uint16Array(64);
  for (let i = 0; i < 64; i++) k[i] = l[2 * i] | (l[2 * i + 1] << 8);
  return k;
}
function rc2DecryptBlock(block: Uint8Array, k: Uint16Array) {
  const r = [0, 1, 2, 3].map((i) => block[2 * i] | (block[2 * i + 1] << 8));
  const s = [1, 2, 3, 5];
  const rot = (x: number, n: number) => ((x >> n) | (x << (16 - n))) & 0xffff;
  let j = 63;
  const mixRound = () => {
    for (let i = 3; i >= 0; i--) {
      r[i] = rot(r[i], s[i]);
      r[i] = (r[i] - k[j--] - (r[(i + 3) % 4] & r[(i + 2) % 4]) - (~r[(i + 3) % 4] & r[(i + 1) % 4])) & 0xffff;
    }
  };
  const mashRound = () => { for (let i = 3; i >= 0; i--) r[i] = (r[i] - k[r[(i + 3) % 4] & 63]) & 0xffff; };
  for (let n = 0; n < 5; n++) mixRound();
  mashRound();
  for (let n = 0; n < 6; n++) mixRound();
  mashRound();
  for (let n = 0; n < 5; n++) mixRound();
  return new Uint8Array(r.flatMap((v) => [v & 0xff, v >> 8]));
}

// MARK: - Password-based decryption

const subtle = () => globalThis.crypto.subtle;
const sha = async (name: string, data: Uint8Array) => new Uint8Array(await subtle().digest(name, data as BufferSource));

/** PKCS#12 key derivation (RFC 7292 appendix B) with SHA-1; id 1 = key, 2 = IV. */
async function pkcs12Kdf(password: string, salt: Uint8Array, iterations: number, id: number, size: number) {
  const u = 20, v = 64;
  const pw = new Uint8Array((password.length + 1) * 2);
  for (let i = 0; i < password.length; i++) { pw[2 * i] = password.charCodeAt(i) >> 8; pw[2 * i + 1] = password.charCodeAt(i) & 0xff; }
  const fill = (src: Uint8Array) => { const n = v * Math.ceil(src.length / v); const out = new Uint8Array(n); for (let i = 0; i < n; i++) out[i] = src[i % src.length]; return src.length ? out : new Uint8Array(); };
  const d = new Uint8Array(v).fill(id);
  let block = concat(fill(salt), fill(pw));
  const out = new Uint8Array(size);
  for (let produced = 0; produced < size;) {
    let a = await sha('SHA-1', concat(d, block));
    for (let i = 1; i < iterations; i++) a = await sha('SHA-1', a);
    out.set(a.subarray(0, Math.min(u, size - produced)), produced);
    produced += u;
    if (produced >= size) break;
    const b = fill(a).subarray(0, v);
    for (let j = 0; j < block.length; j += v) {
      let carry = 1;
      for (let k = v - 1; k >= 0; k--) { carry += block[j + k] + b[k]; block[j + k] = carry & 0xff; carry >>= 8; }
    }
    block = new Uint8Array(block);
  }
  return out;
}

async function decrypt(algorithm: Node, data: Uint8Array, password: string): Promise<Uint8Array> {
  const [alg, params] = algorithm.children!;
  const id = oid(alg);
  if (id === OID.pbes2) {
    const [kdf, scheme] = params.children!;
    if (oid(kdf.children![0]) !== OID.pbkdf2) throw new Error('Unsupported key derivation in the certificate file');
    const kp = kdf.children![1].children!;
    const salt = content(kp[0]);
    const iterations = intValue(kp[1]);
    const prfNode = kp.find((n, i) => i >= 2 && n.tag === 0x30);
    const prf = prfNode ? oid(prfNode.children![0]) : OID.hmacSha1;
    const hash = ({ [OID.hmacSha1]: 'SHA-1', [OID.hmacSha256]: 'SHA-256', [OID.hmacSha384]: 'SHA-384', [OID.hmacSha512]: 'SHA-512' } as Record<string, string>)[prf];
    if (!hash) throw new Error('Unsupported PBKDF2 hash in the certificate file');
    const cipher = oid(scheme.children![0]);
    const iv = content(scheme.children![1]);
    const keyLength = ({ [OID.aes128]: 16, [OID.aes192]: 24, [OID.aes256]: 32, [OID.desEde3]: 24 } as Record<string, number>)[cipher];
    if (!keyLength) throw new Error('Unsupported cipher in the certificate file');
    const base = await subtle().importKey('raw', new TextEncoder().encode(password), 'PBKDF2', false, ['deriveBits']);
    const key = new Uint8Array(await subtle().deriveBits({ name: 'PBKDF2', salt: salt as BufferSource, iterations, hash }, base, keyLength * 8));
    if (cipher === OID.desEde3) return tripleDesDecryptCbc(data, key, iv);
    try {
      const aes = await subtle().importKey('raw', key, 'AES-CBC', false, ['decrypt']);
      return new Uint8Array(await subtle().decrypt({ name: 'AES-CBC', iv: iv as BufferSource }, aes, data as BufferSource));
    } catch { throw new Error('WRONG_PASSWORD'); }
  }
  const salt = content(params.children![0]);
  const iterations = intValue(params.children![1]);
  if (id === OID.pbeSha3Des || id === OID.pbeSha2Des) {
    const key = await pkcs12Kdf(password, salt, iterations, 1, id === OID.pbeSha3Des ? 24 : 16);
    const iv = await pkcs12Kdf(password, salt, iterations, 2, 8);
    return tripleDesDecryptCbc(data, key, iv);
  }
  if (id === OID.pbeShaRc2_40 || id === OID.pbeShaRc2_128) {
    const bitsCount = id === OID.pbeShaRc2_40 ? 40 : 128;
    const key = await pkcs12Kdf(password, salt, iterations, 1, bitsCount / 8);
    const iv = await pkcs12Kdf(password, salt, iterations, 2, 8);
    const k = rc2Keys(key, bitsCount);
    return cbcDecrypt(data, iv, 8, (b) => rc2DecryptBlock(b, k));
  }
  throw new Error('Unsupported encryption in the certificate file (' + id + ')');
}

// MARK: - PKCS#12

export type Identity = { key: Uint8Array; keyType: 'rsa' | 'ec'; curve?: string; certificate: Uint8Array; chain: Uint8Array[]; subject: string; issuer: string;
  notBefore: string; notAfter: string };

/** Reads the private key and certificates of a .p12/.pfx file. Throws `WRONG_PASSWORD` for a wrong password. */
export async function readPkcs12(file: Uint8Array, password: string): Promise<Identity> {
  const [pfx] = parseDer(file);
  if (!pfx?.children || pfx.children.length < 2) throw new Error('Not a PKCS#12 certificate file');
  const auth = pfx.children[1].children!;
  if (oid(auth[0]) !== OID.data) throw new Error('Public-key protected certificate files are not supported');
  const safes = parseDer(octets(auth[1].children![0]))[0].children!;
  const keys: { key: Uint8Array; id: string }[] = [];
  const certs: { der: Uint8Array; id: string }[] = [];
  const hexId = (bag: Node) => {
    const attrs = bag.children!.find((n) => n.tag === 0x31);
    const local = attrs?.children?.find((a) => oid(a.children![0]) === OID.localKeyId);
    return local ? [...content(local.children![1].children![0])].map((b) => b.toString(16).padStart(2, '0')).join('') : '';
  };
  for (const info of safes) {
    const type = oid(info.children![0]);
    let bags: Uint8Array;
    if (type === OID.data) bags = octets(info.children![1].children![0]);
    else if (type === OID.encryptedData) {
      const eci = info.children![1].children![0].children![1].children!;
      const encrypted = eci[2];
      bags = await decrypt(eci[1], encrypted.children ? octets(encrypted) : content(encrypted), password);
    } else continue;
    for (const bag of parseDer(bags)[0].children!) {
      const bagType = oid(bag.children![0]);
      const value = bag.children![1].children![0];
      if (bagType === OID.keyBag) keys.push({ key: value.bytes, id: hexId(bag) });
      else if (bagType === OID.shroudedKeyBag) {
        keys.push({ key: await decrypt(value.children![0], content(value.children![1]), password), id: hexId(bag) });
      } else if (bagType === OID.certBag && oid(value.children![0]) === OID.x509) {
        certs.push({ der: octets(value.children![1].children![0]), id: hexId(bag) });
      }
    }
  }
  if (!keys.length) throw new Error('The certificate file contains no private key');
  if (!certs.length) throw new Error('The certificate file contains no certificate');
  const key = keys[0];
  const own = certs.find((c) => c.id && c.id === key.id) ?? certs[0];
  const pkcs8 = parseDer(key.key)[0];
  const algorithm = pkcs8.children![1].children!;
  const keyType = oid(algorithm[0]) === OID.rsa ? 'rsa' : oid(algorithm[0]) === OID.ec ? 'ec' : null;
  if (!keyType) throw new Error('Only RSA and ECDSA keys can sign');
  const curve = keyType === 'ec' ? ({ [OID.p256]: 'P-256', [OID.p384]: 'P-384', [OID.p521]: 'P-521' } as Record<string, string>)[oid(algorithm[1])] : undefined;
  if (keyType === 'ec' && !curve) throw new Error('Unsupported elliptic curve');
  const info = certificateInfo(own.der);
  return { key: key.key, keyType, curve, certificate: own.der, chain: certs.filter((c) => c !== own).map((c) => c.der), ...info };
}

function nameText(name: Node) {
  for (const rdn of name.children ?? []) for (const atv of rdn.children ?? []) {
    if (oid(atv.children![0]) === OID.commonName) return new TextDecoder().decode(content(atv.children![1]));
  }
  return '';
}
function certificateParts(der: Uint8Array) {
  const tbs = parseDer(der)[0].children![0].children!;
  const offset = tbs[0].tag === 0xa0 ? 1 : 0;
  return { serial: tbs[offset], issuer: tbs[offset + 2], validity: tbs[offset + 3], subject: tbs[offset + 4] };
}
export function certificateInfo(der: Uint8Array) {
  const c = certificateParts(der);
  const time = (n: Node) => {
    const s = new TextDecoder().decode(content(n));
    const full = n.tag === 0x17 ? (Number(s.slice(0, 2)) < 50 ? '20' : '19') + s : s;
    return `${full.slice(0, 4)}-${full.slice(4, 6)}-${full.slice(6, 8)}`;
  };
  return { subject: nameText(c.subject), issuer: nameText(c.issuer), notBefore: time(c.validity.children![0]), notAfter: time(c.validity.children![1]) };
}

// MARK: - CMS SignedData

function utcTime(date: Date) {
  const p = (n: number) => String(n).padStart(2, '0');
  return tlv(0x17, new TextEncoder().encode(`${p(date.getUTCFullYear() % 100)}${p(date.getUTCMonth() + 1)}${p(date.getUTCDate())}${p(date.getUTCHours())}${p(date.getUTCMinutes())}${p(date.getUTCSeconds())}Z`));
}
/** ECDSA raw r‖s → DER SEQUENCE { r, s }. */
function ecdsaDer(raw: Uint8Array) {
  const half = raw.length / 2;
  const integer = (b: Uint8Array) => {
    let i = 0;
    while (i < b.length - 1 && b[i] === 0) i++;
    const v = b.subarray(i);
    return tlv(0x02, v[0] & 0x80 ? concat(new Uint8Array([0]), v) : v);
  };
  return seq(integer(raw.subarray(0, half)), integer(raw.subarray(half)));
}

/** A detached CMS SignedData (adbe.pkcs7.detached) over `signed` with SHA-256. */
export async function signCms(identity: Identity, signed: Uint8Array, when = new Date()): Promise<Uint8Array> {
  const digest = await sha('SHA-256', signed);
  const certHash = await sha('SHA-256', identity.certificate);
  const sha256 = seq(encOid(OID.sha256));
  const attrs = [
    seq(encOid(OID.contentType), set(encOid(OID.data))),
    seq(encOid(OID.signingTime), set(utcTime(when))),
    seq(encOid(OID.messageDigest), set(octet(digest))),
    seq(encOid(OID.signingCertificateV2), set(seq(seq(seq(octet(certHash)))))),
  ];
  const signedAttrs = setOf(attrs);
  let signature: Uint8Array, algorithm: Uint8Array;
  if (identity.keyType === 'rsa') {
    const key = await subtle().importKey('pkcs8', identity.key as BufferSource, { name: 'RSASSA-PKCS1-v1_5', hash: 'SHA-256' }, false, ['sign']);
    signature = new Uint8Array(await subtle().sign('RSASSA-PKCS1-v1_5', key, signedAttrs as BufferSource));
    algorithm = seq(encOid(OID.sha256Rsa), NULL);
  } else {
    const key = await subtle().importKey('pkcs8', identity.key as BufferSource, { name: 'ECDSA', namedCurve: identity.curve! }, false, ['sign']);
    signature = ecdsaDer(new Uint8Array(await subtle().sign({ name: 'ECDSA', hash: 'SHA-256' }, key, signedAttrs as BufferSource)));
    algorithm = seq(encOid(OID.ecdsaSha256));
  }
  const { issuer, serial } = certificateParts(identity.certificate);
  const signerInfo = seq(int(1), seq(issuer.bytes, serial.bytes), sha256,
    concat(new Uint8Array([0xa0]), signedAttrs.subarray(1)), algorithm, octet(signature));
  const signedData = seq(int(1), set(sha256), seq(encOid(OID.data)),
    tlv(0xa0, identity.certificate, ...identity.chain), set(signerInfo));
  return seq(encOid(OID.signedData), tlv(0xa0, signedData));
}

/** "D:YYYYMMDDHHmmSS+hh'mm'" for the signature dictionary's M entry. */
export function pdfDate(date = new Date()) {
  const p = (n: number) => String(Math.floor(Math.abs(n))).padStart(2, '0');
  const offset = -date.getTimezoneOffset();
  return `D:${date.getFullYear()}${p(date.getMonth() + 1)}${p(date.getDate())}${p(date.getHours())}${p(date.getMinutes())}${p(date.getSeconds())}`
    + `${offset >= 0 ? '+' : '-'}${p(offset / 60)}'${p(offset % 60)}'`;
}
