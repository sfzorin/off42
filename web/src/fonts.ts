// Fonts are not built into the wasm module: each font file is fetched the first time a document needs it, kept in
// the browser's Cache Storage (so it also works offline afterwards) and handed over once. LBL42 hands its fonts to the
// engine (`ensureLabelFonts`); the document editor registers the suite's font library with the page
// (`ensureLibraryFonts`), whose files, manifest and previews are built by rust/crates/fonts42/scripts/build-fonts.py.
import { call } from './engine';

const CACHE = 'off42-fonts-v1';
const loading = new Map<string, Promise<void>>();

/** Bytes of a font file served from the app's `fonts/` folder (`public/fonts`), from the cache when fetched before.
 *  Resolved against the app base, not the page, so every tool page shares one copy. */
export async function fontFile(path: string): Promise<Uint8Array> {
  const url = new URL(`${import.meta.env.BASE_URL}fonts/${path}`, location.origin).toString();
  let cache: Cache | undefined;
  try {
    cache = await caches.open(CACHE);
    const hit = await cache.match(url);
    if (hit) return new Uint8Array(await hit.arrayBuffer());
  } catch {
    // Cache Storage is unavailable (private window, insecure origin): fetch every time.
  }
  const response = await fetch(url);
  if (!response.ok) throw new Error(`The font ${path} could not be loaded (HTTP ${response.status}).`);
  const bytes = new Uint8Array(await response.clone().arrayBuffer());
  try {
    await cache?.put(url, response);
  } catch {
    // Quota or storage errors only cost a later re-download.
  }
  return bytes;
}

/** Runs `load` once per key, sharing the promise between callers; a failure is retried on the next call. */
export function once(key: string, load: () => Promise<void>): Promise<void> {
  let pending = loading.get(key);
  if (!pending) {
    pending = load().catch((error) => {
      loading.delete(key);
      throw error;
    });
    loading.set(key, pending);
  }
  return pending;
}

type NeededFont = { id: string; files: string[] };

/** Loads the LBL42 fonts a label document uses that the engine does not have yet. */
export async function ensureLabelFonts(document: object): Promise<void> {
  const needed = JSON.parse(await call<string>('labelCall', 'neededFonts', JSON.stringify({ document }))) as NeededFont[];
  await Promise.all(needed.map((font) => once(`lbl42:${font.id}`, async () => {
    const [regular, bold] = await Promise.all(font.files.map((file) => fontFile(`lbl42/${file}`)));
    await call<boolean>('labelRegisterFont', font.id, regular, bold);
  })));
  // Letters the label fonts lack (Chinese, Arabic, Thai…): the core names one Noto file per script (fonts/scripts).
  const scripts = JSON.parse(await call<string>('labelCall', 'neededScripts', JSON.stringify({ document }))) as NeededScript[];
  // Without the file (offline before it was ever fetched) the label still draws; those letters stay missing until a
  // later request fetches it.
  await Promise.all(scripts.map((script) => once(`lbl42-script:${script.id}`, async () => {
    await call<boolean>('labelRegisterScriptFont', script.id, await fontFile(`scripts/${script.file}`));
  }).catch(() => undefined)));
}
type NeededScript = { id: string; name: string; file: string };

// ---- The suite font library (fonts/suite/, rust/crates/fonts42) ----

type WebFile = { file: string; bytes: number; sha256: string; range: string; unicodeRange?: string };
type LibraryFace = { weight: number; italic: boolean; family: string; web: WebFile[] };
export type LibraryFont = { id: string; name: string; category: string; metric: string[]; similar: string[];
  faces: Partial<Record<FaceKey, LibraryFace>>; scripts: string[] };
type FaceKey = 'regular' | 'bold' | 'italic' | 'boldItalic';
type Manifest = { version: number; fonts: LibraryFont[] };
export type FontPreview = { d: string; advance: number };
/** Text drawn with a font: its family name as the document stores it and the styles it is shown in. */
export type FontUse = { font?: string; text: string; bold?: boolean; italic?: boolean };

export const FONT_CATEGORIES = ['sans', 'serif', 'mono', 'display', 'script'] as const;
const SCRIPT_TESTS: Record<string, RegExp> = { cyrillic: /[\u0400-\u052F\u1C80-\u1C8F\u2DE0-\u2DFF\uA640-\uA69F]/u,
  greek: /[\u0370-\u03FF\u1F00-\u1FFF]/u };

let manifest: Promise<Manifest> | null = null;
let previews: Promise<Record<string, FontPreview>> | null = null;

/** A small JSON file of the library: from the network when online (so updates arrive), else the cached copy. */
async function libraryJson<T>(name: string): Promise<T> {
  const url = new URL(`${import.meta.env.BASE_URL}fonts/suite/${name}`, location.origin).toString();
  let cache: Cache | undefined;
  try {
    cache = await caches.open(CACHE);
  } catch {
    // No Cache Storage: network only.
  }
  try {
    const response = await fetch(url, { cache: 'no-cache' });
    if (!response.ok) throw new Error(`HTTP ${response.status}`);
    await cache?.put(url, response.clone()).catch(() => {});
    return await response.json() as T;
  } catch (error) {
    const hit = await cache?.match(url);
    if (hit) return await hit.json() as T;
    throw new Error(`The font library could not be loaded (${error instanceof Error ? error.message : String(error)}).`);
  }
}

/** The library's catalogue (fonts/suite/manifest.json), loaded once per page. */
export function fontLibrary(): Promise<Manifest> {
  manifest ??= libraryJson<Manifest>('manifest.json').catch((error) => {
    manifest = null;
    throw error;
  });
  return manifest;
}

/** Each library font's name as outline paths (fonts/suite/previews.json, about 100 KB): font menus show what a font
 *  looks like without downloading it. */
export function fontPreviews(): Promise<Record<string, FontPreview>> {
  previews ??= libraryJson<Record<string, FontPreview>>('previews.json').catch((error) => {
    previews = null;
    throw error;
  });
  return previews;
}

const normalise = (name: string) => name.toLowerCase().replace(/[^\p{L}\p{N}]/gu, '');
const WEIGHT_WORDS = ['light', 'semilight', 'semibold', 'bold', 'black', 'medium', 'regular', 'condensed', 'narrow', 'thin'];

/** The library font that draws `family`: the font itself, a metric-compatible substitute (Calibri → Carlito) or a
 *  look-alike (Segoe UI → Noto Sans). The same rules as fonts42::resolve. */
export function resolveFont(library: Manifest, family: string): LibraryFont | null {
  const lookup = (key: string) => library.fonts.find((f) => normalise(f.name) === key || normalise(f.id) === key)
    ?? library.fonts.find((f) => f.metric.some((n) => normalise(n) === key))
    ?? library.fonts.find((f) => f.similar.some((n) => normalise(n) === key)) ?? null;
  const key = normalise(family);
  if (!key) return null;
  const found = lookup(key);
  if (found) return found;
  for (const word of WEIGHT_WORDS) {
    if (key.endsWith(word) && key.length > word.length) {
      const stripped = lookup(key.slice(0, -word.length));
      if (stripped) return stripped;
    }
  }
  return null;
}

/** The CSS family the page registers a library font under; distinct from installed fonts of the same name. */
export const libraryFamily = (font: LibraryFont) => `off42 ${font.name}`;

/** A CSS font-family list for text in `family`: the font itself when the computer has it, then its library
 *  substitute (once loaded), then the editor's defaults. */
export function cssFontFamily(family: string, substitute: LibraryFont | null): string {
  const quote = (name: string) => `"${name.replace(/["\\]/g, '')}"`;
  return [quote(family), ...(substitute ? [quote(libraryFamily(substitute))] : []), 'Arial', '"Noto Sans"', 'sans-serif'].join(', ');
}

function faceFor(font: LibraryFont, bold: boolean, italic: boolean): [FaceKey, LibraryFace] {
  const keys: FaceKey[] = bold && italic ? ['boldItalic', 'bold', 'italic', 'regular'] : bold ? ['bold', 'regular']
    : italic ? ['italic', 'regular'] : ['regular'];
  for (const key of keys) {
    const face = font.faces[key];
    if (face) return [key, face];
  }
  return ['regular', font.faces.regular!];
}

/** Loads the library faces `uses` need (each style once, Latin always and Cyrillic or Greek only when the text has
 *  them) and adds them to `document.fonts`; the browser then redraws the text in them. Resolves to the library fonts
 *  in use by family name. A face that fails to load leaves the text in the fallback font. */
export async function ensureLibraryFonts(uses: FontUse[]): Promise<Map<string, LibraryFont>> {
  const resolved = new Map<string, LibraryFont>();
  if (!uses.some((u) => u.font)) return resolved;
  const library = await fontLibrary();
  const wanted = new Map<string, { font: LibraryFont; key: FaceKey; face: LibraryFace; ranges: Set<string> }>();
  for (const use of uses) {
    if (!use.font) continue;
    const font = resolveFont(library, use.font);
    if (!font) continue;
    resolved.set(use.font, font);
    const [key, face] = faceFor(font, !!use.bold, !!use.italic);
    const id = `${font.id}:${key}`;
    const entry = wanted.get(id) ?? { font, key, face, ranges: new Set(['latin', 'all']) };
    for (const [range, test] of Object.entries(SCRIPT_TESTS)) if (test.test(use.text)) entry.ranges.add(range);
    wanted.set(id, entry);
  }
  const loads: Promise<void>[] = [];
  for (const { font, key, face, ranges } of wanted.values()) {
    for (const file of face.web) {
      if (!ranges.has(file.range)) continue;
      loads.push(once(`suite:${file.file}`, async () => {
        // The content hash in the cache key: a rebuilt font is fetched again instead of served stale from the cache.
        const bytes = await fontFile(`suite/${file.file}?h=${file.sha256.slice(0, 12)}`);
        const descriptors: FontFaceDescriptors = { weight: String(face.weight), style: face.italic ? 'italic' : 'normal' };
        if (file.unicodeRange) descriptors.unicodeRange = file.unicodeRange;
        const fontFace = new FontFace(libraryFamily(font), bytes as BufferSource, descriptors);
        await fontFace.load();
        document.fonts.add(fontFace);
      }).catch((error) => console.warn(`${font.name} ${key}:`, error)));
    }
  }
  await Promise.all(loads);
  return resolved;
}
