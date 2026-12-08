// This worker owns one PDFium document (the editor's latest snapshot) and answers page requests: rendering, the
// characters of a page with their boxes (search, text selection, copy), the text object at a point and replacing a
// text object's text (in-place editing, as the native PDF42 does with PDFium). Closing the editor terminates it.
//
// Requests are `{id, op, ...}`; replies `{id, ...result}` or `{id, error}`. Requests run one after another.
import { init } from '@embedpdf/pdfium';
import pdfiumUrl from '@embedpdf/pdfium/pdfium.wasm?url';

type Engine = Awaited<ReturnType<typeof init>>;
let engineReady: Promise<Engine> | undefined;
let doc = 0;
let docPtr = 0;

async function engine(): Promise<Engine> {
  engineReady ??= (async () => {
    const response = await fetch(pdfiumUrl);
    if (!response.ok) throw new Error('PDFium ' + response.status);
    const e = await init({ wasmBinary: await response.arrayBuffer() });
    e.PDFiumExt_Init();
    return e;
  })();
  return engineReady;
}

const malloc = (e: Engine, size: number) => {
  const ptr = e.pdfium.wasmExports.malloc(size);
  if (!ptr) throw new Error('PDFium memory');
  return ptr;
};
const free = (e: Engine, ptr: number) => { if (ptr) e.pdfium.wasmExports.free(ptr); };

function load(e: Engine, bytes: Uint8Array, password: string) {
  if (doc) e.FPDF_CloseDocument(doc);
  free(e, docPtr);
  doc = 0; docPtr = 0;
  const ptr = malloc(e, bytes.length);
  e.pdfium.HEAPU8.set(bytes, ptr);
  const handle = e.FPDF_LoadMemDocument(ptr, bytes.length, password);
  if (!handle) { free(e, ptr); throw new Error('PDFium ' + e.FPDF_GetLastError()); }
  doc = handle; docPtr = ptr;
  return { pages: e.FPDF_GetPageCount(doc) };
}

function withPage<T>(e: Engine, index: number, f: (page: number) => T): T {
  if (!doc) throw new Error('No PDF loaded');
  const page = e.FPDF_LoadPage(doc, index);
  if (!page) throw new Error('PDFium ' + e.FPDF_GetLastError());
  try { return f(page); } finally { e.FPDF_ClosePage(page); }
}

function withText<T>(e: Engine, page: number, f: (text: number) => T): T {
  const text = e.FPDFText_LoadPage(page);
  if (!text) throw new Error('PDFium could not read page text');
  try { return f(text); } finally { e.FPDFText_ClosePage(text); }
}

/** Renders a page `width` device pixels wide (bounded to 6 MP); `annotations` false leaves annotations out. */
function render(e: Engine, index: number, width: number, annotations: boolean, maxPixels = 6_000_000) {
  return withPage(e, index, (page) => {
    const w = e.FPDF_GetPageWidthF(page), h = e.FPDF_GetPageHeightF(page);
    if (!(w > 0 && h > 0 && Number.isFinite(w + h))) throw new Error('Invalid PDF page size');
    const scale = Math.min(width / w, 8192 / Math.max(w, h), Math.sqrt(maxPixels / (w * h)));
    const pw = Math.max(1, Math.round(w * scale)), ph = Math.max(1, Math.round(h * scale));
    const bitmap = e.FPDFBitmap_Create(pw, ph, 1);
    if (!bitmap) throw new Error('PDFium bitmap');
    try {
      e.FPDFBitmap_FillRect(bitmap, 0, 0, pw, ph, 0xffffffff);
      // 0x01 draws annotations, 0x10 reverses the byte order so the buffer is RGBA for ImageData.
      e.FPDF_RenderPageBitmap(bitmap, page, 0, 0, pw, ph, 0, (annotations ? 0x01 : 0) | 0x10);
      const offset = e.FPDFBitmap_GetBuffer(bitmap);
      const pixels = e.pdfium.HEAPU8.slice(offset, offset + pw * ph * 4);
      return { width: pw, height: ph, pixels };
    } finally { e.FPDFBitmap_Destroy(bitmap); }
  });
}

/** All characters of a page: the text (one UTF-16 unit per character) and four numbers per character
 *  (left, right, bottom, top in PDF user space; zeros for characters without a box). */
function text(e: Engine, index: number) {
  return withPage(e, index, (page) => withText(e, page, (tp) => {
    const count = Math.max(0, e.FPDFText_CountChars(tp));
    const boxes = new Float64Array(count * 4);
    const out = malloc(e, 32);
    let chars = '';
    try {
      for (let i = 0; i < count; i++) {
        const code = e.FPDFText_GetUnicode(tp, i);
        chars += String.fromCharCode(code > 0xffff ? 0xfffd : code);
        if (e.FPDFText_GetCharBox(tp, i, out, out + 8, out + 16, out + 24)) {
          for (let k = 0; k < 4; k++) boxes[i * 4 + k] = e.pdfium.getValue(out + k * 8, 'double');
        }
      }
    } finally { free(e, out); }
    return { chars, boxes };
  }));
}

function objectText(e: Engine, object: number, tp: number): string {
  const length = e.FPDFTextObj_GetText(object, tp, 0, 0);
  if (length < 2 || length > 2_000_000) throw new Error('This text cannot be decoded safely');
  const buffer = malloc(e, length);
  try {
    e.FPDFTextObj_GetText(object, tp, buffer, length);
    return e.pdfium.UTF16ToString(buffer);
  } finally { free(e, buffer); }
}

function bounds(e: Engine, object: number): number[] | null {
  const out = malloc(e, 16);
  try {
    if (!e.FPDFPageObj_GetBounds(object, out, out + 4, out + 8, out + 12)) return null;
    return [0, 1, 2, 3].map((k) => e.pdfium.getValue(out + k * 4, 'float'));
  } finally { free(e, out); }
}

/** The page-level text object under a point (PDF user space): its index, text and bounds. */
function objectAt(e: Engine, index: number, x: number, y: number) {
  return withPage(e, index, (page) => withText(e, page, (tp) => {
    const char = e.FPDFText_GetCharIndexAtPos(tp, x, y, 4, 4);
    if (char < 0) return { found: false };
    const hit = e.FPDFText_GetTextObject(tp, char);
    if (!hit) return { found: false };
    const count = e.FPDFPage_CountObjects(page);
    for (let i = 0; i < count; i++) {
      if (e.FPDFPage_GetObject(page, i) === hit) {
        return { found: true, index: i, text: objectText(e, hit, tp), bounds: bounds(e, hit) };
      }
    }
    return { found: false, nested: true };
  }));
}

type Evidence = { kind: number; bounds: number[] | null; text: string | null };

function evidence(e: Engine, page: number, tp: number, i: number): Evidence {
  const object = e.FPDFPage_GetObject(page, i);
  const kind = e.FPDFPageObj_GetType(object);
  return { kind, bounds: bounds(e, object), text: kind === 1 ? objectText(e, object, tp) : null };
}

const sameBounds = (a: number[] | null, b: number[] | null) =>
  (!a && !b) || (!!a && !!b && a.every((v, i) => Math.abs(v - b[i]) < 0.01));

function save(e: Engine, document = doc): Uint8Array {
  const writer = e.PDFiumExt_OpenFileWriter();
  try {
    if (!e.PDFiumExt_SaveAsCopy(document, writer)) throw new Error('PDFium could not save the edited PDF');
    const size = e.PDFiumExt_GetFileWriterSize(writer);
    const ptr = malloc(e, size);
    try {
      e.PDFiumExt_GetFileWriterData(writer, ptr, size);
      return e.pdfium.HEAPU8.slice(ptr, ptr + size);
    } finally { free(e, ptr); }
  } finally { e.PDFiumExt_CloseFileWriter(writer); }
}

// SCN42 builds a new page tree. PDFium imports page contents and resources without merging source form dictionaries.
function assemblePages(e: Engine, pages: { pdf: Uint8Array; index: number }[]) {
  const output = e.FPDF_CreateNewDocument();
  if (!output) throw new Error('PDFium could not create a PDF');
  try {
    let source: Uint8Array | undefined;
    for (const [position, page] of pages.entries()) {
      if (page.pdf !== source) { load(e, page.pdf, ''); source = page.pdf; }
      if (!e.FPDF_ImportPages(output, doc, String(page.index + 1), position)) throw new Error(`Cannot import page ${page.index + 1}`);
    }
    return save(e, output);
  } finally { e.FPDF_CloseDocument(output); }
}

/**
 * Replaces the text of page object `index` (empty text deletes it). With `font` (TrueType bytes) the object is
 * recreated in that font at the same matrix, size and colour, for text the original font cannot show. The result
 * is checked like the native editor does: every other page object keeps its kind, text and bounds, and the edited
 * object reads back the requested text. Returns the edited PDF.
 */
function editText(e: Engine, pageIndex: number, index: number, original: string, replacement: string, font?: Uint8Array) {
  if (replacement.includes('\0')) throw new Error('Text cannot contain NUL');
  let before: Evidence[] = [];
  let count = 0;
  withPage(e, pageIndex, (page) => {
    count = e.FPDFPage_CountObjects(page);
    if (count < 0 || count > 100_000) throw new Error('Page object count exceeds the editing limit');
    let tp = e.FPDFText_LoadPage(page);
    try {
      before = Array.from({ length: count }, (_, i) => evidence(e, page, tp, i));
      const object = e.FPDFPage_GetObject(page, index);
      if (!object || e.FPDFPageObj_GetType(object) !== 1 || objectText(e, object, tp) !== original) {
        throw new Error('The text changed before editing; select it again');
      }
      const wide = (s: string) => {
        const ptr = malloc(e, (s.length + 1) * 2);
        e.pdfium.stringToUTF16(s, ptr, (s.length + 1) * 2);
        return ptr;
      };
      if (replacement === '') {
        e.FPDFText_ClosePage(tp); tp = 0;
        if (!e.FPDFPage_RemoveObject(page, object)) throw new Error('PDFium could not remove the text');
        e.FPDFPageObj_Destroy(object);
      } else if (font) {
        if (e.FPDFPageObj_CountMarks(object) !== 0) throw new Error('Font replacement cannot preserve marked text');
        if (e.FPDFTextObj_GetTextRenderMode(object) !== 0) throw new Error('Font replacement requires filled text');
        if (e.FPDFPageObj_HasTransparency(object)) throw new Error('Font replacement cannot preserve transparency');
        const scratch = malloc(e, 64);
        let fontHandle = 0, fontPtr = 0, created = 0, text = 0;
        try {
          if (!e.FPDFPageObj_GetMatrix(object, scratch)) throw new Error('Cannot read the text matrix');
          if (!e.FPDFTextObj_GetFontSize(object, scratch + 24)) throw new Error('Cannot read the font size');
          if (!e.FPDFPageObj_GetFillColor(object, scratch + 28, scratch + 32, scratch + 36, scratch + 40)) throw new Error('Cannot read the text colour');
          const size = e.pdfium.getValue(scratch + 24, 'float');
          const [r, g, b, a] = [28, 32, 36, 40].map((o) => e.pdfium.getValue(scratch + o, 'i32'));
          fontPtr = malloc(e, font.length);
          e.pdfium.HEAPU8.set(font, fontPtr);
          fontHandle = e.FPDFText_LoadFont(doc, fontPtr, font.length, 2, true);
          if (!fontHandle) throw new Error('PDFium could not load the replacement font');
          created = e.FPDFPageObj_CreateTextObj(doc, fontHandle, size);
          if (!created) throw new Error('PDFium could not create replacement text');
          text = wide(replacement);
          if (!e.FPDFText_SetText(created, text) || !e.FPDFPageObj_SetMatrix(created, scratch)
            || !e.FPDFPageObj_SetFillColor(created, r, g, b, a)) {
            e.FPDFPageObj_Destroy(created);
            throw new Error('Could not prepare the replacement text');
          }
          e.FPDFText_ClosePage(tp); tp = 0;
          if (!e.FPDFPage_RemoveObject(page, object)) { e.FPDFPageObj_Destroy(created); throw new Error('Could not remove the original text'); }
          e.FPDFPageObj_Destroy(object);
          if (!e.FPDFPage_InsertObjectAtIndex(page, created, index)) { e.FPDFPageObj_Destroy(created); throw new Error('Could not insert the replacement text'); }
        } finally {
          free(e, scratch); free(e, text);
          if (fontHandle) e.FPDFFont_Close(fontHandle);
          free(e, fontPtr);
        }
      } else {
        const text = wide(replacement);
        try {
          if (!e.FPDFText_SetText(object, text)) throw new Error('PDFium could not apply the text in the existing font');
        } finally { free(e, text); }
      }
      if (!e.FPDFPage_GenerateContent(page)) throw new Error('PDFium could not regenerate the page content');
    } finally { if (tp) e.FPDFText_ClosePage(tp); }
  });
  const bytes = save(e);
  // Verify on a fresh load of the saved bytes; on failure the caller keeps the previous document.
  load(e, bytes, '');
  withPage(e, pageIndex, (page) => withText(e, page, (tp) => {
    const expected = count - (replacement === '' ? 1 : 0);
    if (e.FPDFPage_CountObjects(page) !== expected) throw new Error('The edited PDF failed the page object check');
    before.forEach((original, i) => {
      if (i === index) return;
      const now = evidence(e, page, tp, i - (replacement === '' && i > index ? 1 : 0));
      if (now.kind !== original.kind || now.text !== original.text || !sameBounds(now.bounds, original.bounds)) {
        throw new Error('The edit would change another object on the page; it was not applied');
      }
    });
    if (replacement !== '') {
      const object = e.FPDFPage_GetObject(page, index);
      if (!object || objectText(e, object, tp) !== replacement) {
        throw new Error('FONT: the existing font cannot show this text');
      }
    }
  }));
  return bytes;
}

let queue: Promise<unknown> = Promise.resolve();

self.onmessage = ({ data }: MessageEvent<{ id: number; op: string; [key: string]: unknown }>) => {
  queue = queue.then(async () => {
    try {
      const e = await engine();
      let result: Record<string, unknown>;
      const transfer: Transferable[] = [];
      switch (data.op) {
        case 'assemblePages': {
          const bytes = assemblePages(e, data.pages as { pdf: Uint8Array; index: number }[]);
          transfer.push(bytes.buffer); result = { bytes };
          break;
        }
        case 'load': result = load(e, data.bytes as Uint8Array, (data.password as string) ?? ''); break;
        case 'render': {
          const r = render(e, data.page as number, data.width as number, data.annotations !== false, (data.maxPixels as number) ?? 6_000_000);
          transfer.push(r.pixels.buffer);
          result = r;
          break;
        }
        case 'text': {
          const r = text(e, data.page as number);
          transfer.push(r.boxes.buffer);
          result = r;
          break;
        }
        case 'objectAt': result = objectAt(e, data.page as number, data.x as number, data.y as number); break;
        case 'editText': {
          const bytes = editText(e, data.page as number, data.index as number, data.original as string, data.text as string, data.font as Uint8Array | undefined);
          transfer.push(bytes.buffer);
          result = { bytes };
          break;
        }
        default: throw new Error('Unknown PDF request ' + data.op);
      }
      (self as unknown as Worker).postMessage({ id: data.id, ...result }, transfer);
    } catch (error) {
      (self as unknown as Worker).postMessage({ id: data.id, error: error instanceof Error ? error.message : String(error) });
    }
  });
};
