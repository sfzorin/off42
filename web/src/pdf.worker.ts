// This worker owns one PDFium document and its backing buffer. Closing the viewer terminates the worker.
import { init } from '@embedpdf/pdfium';
import pdfiumUrl from '@embedpdf/pdfium/pdfium.wasm?url';

async function open(bytes: Uint8Array) {
  const response = await fetch(pdfiumUrl);
  if (!response.ok) throw new Error('PDFium ' + response.status);
  const engine = await init({ wasmBinary: await response.arrayBuffer() });
  engine.PDFiumExt_Init();
  const heap = engine.pdfium;
  const ptr = heap.wasmExports.malloc(bytes.length);
  if (!ptr) throw new Error('PDFium memory');
  heap.HEAPU8.set(bytes, ptr);
  const doc = engine.FPDF_LoadMemDocument(ptr, bytes.length, '');
  if (!doc) {
    heap.wasmExports.free(ptr);
    throw new Error('PDFium ' + engine.FPDF_GetLastError());
  }
  return { engine, doc };
}

let documentReady: ReturnType<typeof open>;
self.onmessage = async ({data}: MessageEvent<{bytes?: Uint8Array; page: number; width: number; id: number}>) => {
  try {
    if (data.bytes) documentReady = open(data.bytes);
    const {engine, doc} = await documentReady;
    const page = engine.FPDF_LoadPage(doc, data.page);
    if (!page) throw new Error('PDFium ' + engine.FPDF_GetLastError());
    try {
      const w = engine.FPDF_GetPageWidth(page), h = engine.FPDF_GetPageHeight(page);
      if (!(w > 0 && h > 0 && Number.isFinite(w + h))) throw new Error('Invalid PDF page size');
      const scale = Math.min(data.width / w, 4096 / Math.max(w,h), Math.sqrt(6_000_000 / (w*h)));
      const width = Math.max(1, Math.round(w*scale)), height = Math.max(1, Math.round(h*scale));
      const bitmap = engine.FPDFBitmap_Create(width, height, 1);
      if (!bitmap) throw new Error('PDFium bitmap');
      try {
        engine.FPDFBitmap_FillRect(bitmap, 0, 0, width, height, 0xffffffff);
        engine.FPDF_RenderPageBitmap(bitmap, page, 0, 0, width, height, 0, 0x11);
        const offset = engine.FPDFBitmap_GetBuffer(bitmap);
        const pixels = engine.pdfium.HEAPU8.slice(offset, offset + width*height*4);
        self.postMessage({id: data.id, width, height, pixels}, {transfer:[pixels.buffer]});
      } finally { engine.FPDFBitmap_Destroy(bitmap); }
    } finally { engine.FPDF_ClosePage(page); }
  } catch (error) { self.postMessage({id: data.id, error: String(error)}); }
};
