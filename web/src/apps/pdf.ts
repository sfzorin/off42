// PDF: the web counterpart of PDF42. The document stays open in the engine (pdf42-core through off42-wasm/src/pdf.rs)
// with its Undo history; every edit is one engine command. Pages are drawn by PDFium in pdf.worker.ts from the
// engine's latest snapshot, so what the page shows is exactly what Download writes. In-place text edits run in
// PDFium and open the result as a new engine document (one more Undo step across documents).
import { el } from '../dom';
import { call, json } from '../engine';
import { fontFile } from '../fonts';
import { language, t } from '../i18n';
import { icon } from '../icons';
import { type Context, type Editor, fileAppFor, fullScreenItem, openFile, statusZoom } from '../shell/app';
import { type Box, type ChangePhase, ObjectLayer, type Rail, colorButton, colorWell, numberField, row, section, stepper, thumbRail } from '../shell/kit';
import { type MenuItem, SEP, ask, attempt, busy, errorNote, notify, showMenu, tool, showAttached } from '../shell/ui';
import { MIME, bytesText, download, message, number, percent, shortcut, today } from '../shell/util';
import { chooseMark, renderMark, type Mark, type StampTemplate } from '../shared/marks';
import { signWithCertificate } from './pdf-sign';
import { pageNumber } from './presentations';

// MARK: - Engine types

type Colour = [number, number, number];
type Style = { stroke: Colour; width: number; fill: Colour | null };
type PageInfo = { box: [number, number, number, number]; rotation: number };
type Widget = { name: string; kind: string; page: number; rect: number[]; value: string; options: string[]; multiline: boolean };
export type PdfState = {
  pages: PageInfo[]; current: number; canUndo: boolean; canRedo: boolean; dirty: boolean; editable: boolean; signed: boolean;
  canReorder: boolean; canRestructure: boolean; canRedact: boolean; protected: boolean; metadata: Record<string, string>; bookmarks: string[];
  attachments: string[]; formFields: { name: string; kind: string; value: string }[]; widgets: Widget[];
  pageLabels: string[] | null; decorations: { watermark: boolean; pageNumbers: boolean; headerFooter: boolean };
};
type Annot = { id: string; subtype: string; rect: number[]; contents: string; new: boolean; image: boolean; style: Style | null };
type PageText = { chars: string; boxes: Float64Array };
type Tool = 'select' | 'edittext' | 'highlight' | 'underline' | 'strikeout' | 'pen' | 'rectangle' | 'ellipse' | 'line' | 'arrow'
  | 'whiteout' | 'textbox' | 'note' | 'redact';

// MARK: - Geometry: PDF user space ↔ the displayed page (points from its top-left, after /Rotate)

const viewSize = (p: PageInfo) => {
  const w = p.box[2] - p.box[0], h = p.box[3] - p.box[1];
  return p.rotation % 180 ? { w: h, h: w } : { w, h };
};
function toView(p: PageInfo, x: number, y: number): [number, number] {
  const [x0, y0, x1, y1] = p.box;
  switch (((p.rotation % 360) + 360) % 360) {
    case 90: return [y - y0, x - x0];
    case 180: return [x1 - x, y - y0];
    case 270: return [y1 - y, x1 - x];
    default: return [x - x0, y1 - y];
  }
}
function toPdf(p: PageInfo, u: number, v: number): [number, number] {
  const [x0, y0, x1, y1] = p.box;
  switch (((p.rotation % 360) + 360) % 360) {
    case 90: return [x0 + v, y0 + u];
    case 180: return [x1 - u, y0 + v];
    case 270: return [x1 - v, y1 - u];
    default: return [x0 + u, y1 - v];
  }
}
function rectToBox(p: PageInfo, r: number[]): Box {
  const [a, b] = toView(p, r[0], r[1]), [c, d] = toView(p, r[2], r[3]);
  return { x: Math.min(a, c), y: Math.min(b, d), w: Math.abs(c - a), h: Math.abs(d - b) };
}
function boxToRect(p: PageInfo, b: Box): [number, number, number, number] {
  const [a, c] = toPdf(p, b.x, b.y), [d, e] = toPdf(p, b.x + b.w, b.y + b.h);
  return [Math.min(a, d), Math.min(c, e), Math.max(a, d), Math.max(c, e)];
}
const hex = (c: Colour) => '#' + c.map((v) => Math.round(v * 255).toString(16).padStart(2, '0')).join('');
const unhex = (s: string): Colour => [1, 3, 5].map((i) => parseInt(s.slice(i, i + 2), 16) / 255) as Colour;
const MM = 72 / 25.4;
/** Inline geometry for `el` props (its typing wants a CSSStyleDeclaration; a string sets cssText). */
const css = (text: string) => text as unknown as CSSStyleDeclaration;

/** "1-3, 5" → zero-based page indices (in order, without duplicates). */
export function parsePages(text: string, count: number): number[] {
  const out: number[] = [];
  for (const part of text.split(/[,;\s]+/).filter(Boolean)) {
    const m = /^(\d+)(?:\s*[-–]\s*(\d+))?$/.exec(part);
    if (!m) throw new Error(t('pdf.badRange'));
    const a = Number(m[1]), b = Number(m[2] ?? m[1]);
    if (a < 1 || b < 1 || a > count || b > count) throw new Error(t('pdf.badRange'));
    for (let i = a; a <= b ? i <= b : i >= b; i += a <= b ? 1 : -1) if (!out.includes(i - 1)) out.push(i - 1);
  }
  if (!out.length) throw new Error(t('pdf.badRange'));
  return out;
}

/** RGBA pixels of a PNG (for image stamps). */
/** Decodes a PNG to RGBA, scaled down to at most `maxWidth` × `maxHeight` and 4 megapixels (the core's limit for an
    image stamp; more would only enlarge the file). */
async function pngPixels(png: Uint8Array, maxWidth = Infinity, maxHeight = Infinity) {
  const bitmap = await createImageBitmap(new Blob([png as BlobPart], { type: MIME.png }));
  const k = Math.min(1, maxWidth / bitmap.width, maxHeight / bitmap.height, Math.sqrt(4_000_000 / (bitmap.width * bitmap.height)));
  const width = Math.max(1, Math.floor(bitmap.width * k)), height = Math.max(1, Math.floor(bitmap.height * k));
  const canvas = el('canvas', { width, height });
  const g = canvas.getContext('2d')!;
  g.imageSmoothingQuality = 'high';
  g.drawImage(bitmap, 0, 0, width, height);
  bitmap.close();
  return { width, height, rgba: new Uint8Array(g.getImageData(0, 0, width, height).data.buffer) };
}

// MARK: - PDFium worker

export class Renderer {
  private worker = new Worker(new URL('../pdf.worker.ts', import.meta.url), { type: 'module' });
  private next = 1;
  private pending = new Map<number, { resolve: (v: never) => void; reject: (e: Error) => void }>();
  generation = 0;
  constructor() {
    this.worker.onmessage = ({ data }) => {
      const p = this.pending.get(data.id);
      if (!p) return;
      this.pending.delete(data.id);
      if (data.error) p.reject(new Error(data.error)); else p.resolve(data as never);
    };
    this.worker.onerror = (e) => { for (const p of this.pending.values()) p.reject(new Error(e.message || 'PDFium')); this.pending.clear(); };
  }
  request<T>(op: string, payload: Record<string, unknown> = {}, transfer: Transferable[] = []): Promise<T> {
    const id = this.next++;
    return new Promise<T>((resolve, reject) => {
      this.pending.set(id, { resolve: resolve as (v: never) => void, reject });
      this.worker.postMessage({ id, op, ...payload }, transfer);
    });
  }
  load(bytes: Uint8Array, password = '') {
    this.generation++;
    return this.request<{ pages: number }>('load', { bytes: bytes.slice(), password });
  }
  dispose() { this.worker.terminate(); }
}

// MARK: - Dialogs

type Field = { key: string; label: string; type?: 'text' | 'password' | 'number' | 'select' | 'textarea' | 'checkbox' | 'colour';
  value?: string | number | boolean; options?: [string, string][]; hint?: string };

/** A small modal form; resolves with the values, or null when cancelled. `check` may refuse values with a message. */
function formDialog(title: string, fields: Field[], ok: string, options: { intro?: string; check?: (v: Record<string, string>) => string | null; danger?: boolean } = {}):
  Promise<Record<string, string> | null> {
  return new Promise((resolve) => {
    const inputs = new Map<string, HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement>();
    const rows = fields.map((f) => {
      let input: HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement;
      if (f.type === 'select') input = el('select', {}, ...(f.options ?? []).map(([v, l]) => el('option', { value: v, textContent: l, selected: v === String(f.value) })));
      else if (f.type === 'textarea') input = el('textarea', { rows: 3, value: String(f.value ?? ''), dir: 'auto' });
      else if (f.type === 'checkbox') input = el('input', { type: 'checkbox', checked: !!f.value });
      else if (f.type === 'colour') input = el('input', { type: 'color', value: String(f.value ?? '#000000') });
      else input = el('input', { type: f.type ?? 'text', value: String(f.value ?? ''), dir: 'auto', autocomplete: f.type === 'password' ? 'new-password' : 'off' });
      input.name = f.key;
      inputs.set(f.key, input);
      return f.type === 'checkbox'
        ? el('label', { className: 'check' }, input, el('span', { textContent: f.label }))
        : el('label', { className: 'field' }, el('span', { className: 'field-label', textContent: f.label }), input,
          f.hint ? el('span', { className: 'muted small', textContent: f.hint }) : null);
    });
    const error = el('p', { role: 'alert', className: 'error-text' });
    const submit = el('button', { type: 'submit', className: `pill-button${options.danger ? ' danger' : ''}`, textContent: ok });
    const cancel = el('button', { type: 'button', className: 'outline-button', textContent: t('common.cancel') });
    const form = el('form', { className: 'pdf-dialog-form' }, el('h2', { textContent: title }),
      options.intro ? el('p', { className: 'muted', textContent: options.intro }) : null, ...rows, error,
      el('div', { className: 'dialog-actions' }, cancel, submit));
    const dialog = el('dialog', { className: 'pdf-dialog', aria: { label: title } }, form);
    let result: Record<string, string> | null = null;
    dialog.addEventListener('close', () => { dialog.remove(); resolve(result); });
    cancel.onclick = () => dialog.close();
    form.onsubmit = (e) => {
      e.preventDefault();
      const values: Record<string, string> = {};
      for (const [k, input] of inputs) values[k] = input instanceof HTMLInputElement && input.type === 'checkbox' ? String(input.checked) : input.value;
      const problem = options.check?.(values);
      if (problem) { error.textContent = problem; return; }
      result = values;
      dialog.close();
    };
    document.body.append(dialog);
    showAttached(dialog);
    (inputs.values().next().value as HTMLElement | undefined)?.focus();
  });
}

const pickFiles = (accept: string, multiple: boolean): Promise<File[]> => new Promise((resolve) => {
  const input = el('input', { type: 'file', accept, multiple });
  input.addEventListener('change', () => resolve([...(input.files ?? [])]));
  input.addEventListener('cancel', () => resolve([]));
  input.click();
});

// MARK: - Opening (password)

async function openEngine(file: { name: string; bytes: Uint8Array }): Promise<{ handle: number; password: string } | null> {
  let password = '';
  let wrong = false;
  for (;;) {
    const r = await json<{ handle?: number; password?: boolean; wrong?: boolean }>('pdfOpen', file.bytes, password);
    if (r.handle) return { handle: r.handle, password };
    wrong = !!r.wrong;
    const values = await formDialog(t('pdf.passwordTitle'), [{ key: 'password', label: t('pdf.password'), type: 'password' }], t('pdf.unlock'),
      { intro: wrong ? t('pdf.passwordWrong') : t('pdf.passwordText', { name: file.name }) });
    if (!values) return null;
    password = values.password;
  }
}

/** A new PDF (File ▸ New, the start screen's New card): one empty A4 page, a complete file with a cross-reference table. */
export function blankPdf(): Uint8Array {
  const objects = ['<< /Type /Catalog /Pages 2 0 R >>', '<< /Type /Pages /Kids [3 0 R] /Count 1 >>',
    '<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595.28 841.89] /Resources << >> /Contents 4 0 R >>',
    '<< /Length 0 >>\nstream\n\nendstream', '<< /Producer (OFF42) >>'];
  let out = '%PDF-1.7\n';
  const offsets: number[] = [];
  objects.forEach((body, i) => {
    offsets.push(out.length);
    out += `${i + 1} 0 obj\n${body}\nendobj\n`;
  });
  const xref = out.length;
  out += `xref\n0 ${objects.length + 1}\n0000000000 65535 f \n${offsets.map((o) => `${String(o).padStart(10, '0')} 00000 n \n`).join('')}`;
  out += `trailer\n<< /Size ${objects.length + 1} /Root 1 0 R /Info 5 0 R >>\nstartxref\n${xref}\n%%EOF\n`;
  return new TextEncoder().encode(out);
}

// MARK: - The editor

export async function viewPdf(ctx: Context): Promise<Editor> {
  const { file } = ctx;
  const opened = await openEngine(file);
  if (!opened) {
    return {
      body: el('div', { className: 'canvas pdf-canvas' }, el('article', { className: 'summary-page' },
        icon('lock', 'icon big'), el('h1', { textContent: t('pdf.encrypted') }), el('p', { className: 'muted', textContent: t('pdf.encryptedCancelled') }),
        el('button', { type: 'button', className: 'pill-button', textContent: t('pdf.unlock'), onclick: () => attempt(() => openFile(file, fileAppFor(file.name))) }))),
      toolbar: [], exports: [],
    };
  }
  let handle = opened.handle;
  let state = await json<PdfState>('pdfState', handle);
  const renderer = new Renderer();
  // Documents replaced by in-place text edits, for Undo/Redo across them.
  const past: number[] = [];
  const future: number[] = [];
  let savedHandle = handle;
  let everEdited = false;
  let closed = false;
  let snapshot = state.protected ? await call<Uint8Array>('pdfSave', handle, false) : file.bytes;
  await renderer.load(snapshot);

  // MARK: Settings
  let activeTool: Tool = 'select';
  let colour: Colour = [0.85, 0.12, 0.2];
  let markColour: Colour = [1, 0.85, 0];
  let lineWidth = 2;
  let zoom = 0; // 0: fit width, -1: fit page, otherwise percent
  let zoomStatus: { sync: () => void } | undefined;
  let scale = 1;
  let current = 0;
  const texts = new Map<number, Promise<PageText>>();
  const annots = new Map<number, Annot[]>();
  let selection: { page: number; start: number; end: number } | null = null;
  let selected: { page: number; id: string } | null = null;
  let hits: { page: number; start: number; end: number }[] = [];
  let hit = -1;

  const editable = () => state.editable && !closed;
  const pageInfo = (i: number) => state.pages[i];
  const styleFor = (kind: Tool): Style | null => {
    if (kind === 'whiteout') return { stroke: [1, 1, 1], width: 0, fill: [1, 1, 1] };
    if (kind === 'highlight' || kind === 'underline' || kind === 'strikeout') return { stroke: kind === 'highlight' ? markColour : colour, width: Math.max(1, lineWidth / 2), fill: null };
    return { stroke: colour, width: lineWidth, fill: null };
  };

  // MARK: Layout: a scrolling column of pages
  const stage = el('div', { className: 'pdf-stage', tabIndex: -1, aria: { label: t('pdf.pages') } });
  const column = el('div', { className: 'pdf-column' });
  stage.append(column);
  type PageView = { root: HTMLElement; canvas: HTMLCanvasElement; marks: HTMLElement; forms: HTMLElement; draft: HTMLElement;
    layer: ObjectLayer; drawn: number; rendering: boolean; visible: boolean };
  let views: PageView[] = [];

  const fitScale = () => {
    const width = Math.max(200, stage.clientWidth - 48);
    const widest = Math.max(...state.pages.map((p) => viewSize(p).w));
    if (zoom > 0) return zoom / 100;
    if (zoom === 0) return Math.min(4, width / widest);
    const tallest = Math.max(...state.pages.map((p) => viewSize(p).h));
    return Math.min(4, width / widest, Math.max(100, stage.clientHeight - 32) / tallest);
  };

  const observer = new IntersectionObserver((entries) => {
    for (const entry of entries) {
      const i = views.findIndex((v) => v.root === entry.target);
      if (i < 0) continue;
      views[i].visible = entry.isIntersecting;
      if (entry.isIntersecting) showPage(i);
    }
  }, { root: stage, rootMargin: '600px 0px' });

  const buildPages = () => {
    observer.disconnect();
    views = state.pages.map((_, i) => {
      const canvas = el('canvas', { className: 'pdf-paper', aria: { label: `${t('pdf.page')} ${i + 1}` } });
      const marks = el('div', { className: 'pdf-marks' });
      const forms = el('div', { className: 'pdf-forms' });
      const draft = el('div', { className: 'pdf-draft' });
      const layer = new ObjectLayer({
        width: 1, height: 1, scale: () => scale, nudge: 1,
        onSelect: (ids) => { selected = ids.length === 1 ? { page: i, id: ids[0] } : null; for (const v of views) if (v.layer !== layer) v.layer.select([], false); renderInspector(); },
        onChange: (changes, phase) => attempt(() => layerChange(i, changes, phase)),
        onDelete: (ids) => attempt(() => deleteAnnotations(i, ids)),
        onOpen: (id) => attempt(() => openAnnotation(i, id)),
        onBackground: (point, e) => background(i, point, e),
      });
      const root = el('div', { className: 'pdf-page', dataset: { page: String(i) } }, canvas, marks, layer.element, forms, draft,
        el('span', { className: 'pdf-page-label', textContent: state.pageLabels?.[i] ?? String(i + 1) }));
      return { root, canvas, marks, forms, draft, layer, drawn: -1, rendering: false, visible: false };
    });
    column.replaceChildren(...views.map((v) => v.root));
    layout();
    views.forEach((v) => observer.observe(v.root));
  };

  const layout = () => {
    scale = fitScale();
    zoomStatus?.sync();
    state.pages.forEach((p, i) => {
      const v = views[i];
      if (!v) return;
      const { w, h } = viewSize(p);
      v.root.style.width = `${w * scale}px`;
      v.root.style.height = `${h * scale}px`;
      v.layer.setSize(w, h);
      drawMarks(i);
      drawForms(i);
      if (v.visible) showPage(i);
    });
  };

  /** Renders a page (when its pixels are stale for the current snapshot or zoom) and its annotation boxes. */
  const showPage = (i: number) => {
    const v = views[i];
    if (!v) return;
    const target = Math.round(viewSize(state.pages[i]).w * scale * devicePixelRatio);
    const key = renderer.generation * 100000 + target;
    if (v.drawn !== key && !v.rendering) {
      v.rendering = true;
      const generation = renderer.generation;
      renderer.request<{ width: number; height: number; pixels: Uint8Array }>('render', { page: i, width: target })
        .then((r) => {
          if (closed || generation !== renderer.generation || views[i] !== v) return;
          v.canvas.width = r.width;
          v.canvas.height = r.height;
          v.canvas.getContext('2d')!.putImageData(new ImageData(new Uint8ClampedArray(r.pixels.buffer as ArrayBuffer), r.width, r.height), 0, 0);
          v.drawn = key;
          v.root.classList.add('ready');
        })
        .catch((error) => { if (!closed) v.root.replaceChildren(errorNote(message(error))); })
        .finally(() => {
          v.rendering = false;
          if (!closed && views[i] === v && v.visible && v.drawn !== renderer.generation * 100000 + Math.round(viewSize(state.pages[i]).w * scale * devicePixelRatio)) showPage(i);
        });
    }
    if (!annots.has(i)) loadAnnotations(i);
  };

  const loadAnnotations = async (i: number) => {
    // The editor may close, or an edit may replace the engine handle, while this request is on its way; the old
    // handle is then closed and its answer (or error) no longer describes the page on screen.
    const asked = handle;
    let list: Annot[];
    try {
      list = await json<Annot[]>('pdfAnnotations', asked, i);
    } catch (error) {
      if (closed || asked !== handle) return;
      throw error;
    }
    if (closed || asked !== handle || i >= state.pages.length) return;
    annots.set(i, list);
    const p = pageInfo(i);
    views[i]?.layer.setItems(list.map((a) => ({ id: a.id, ...rectToBox(p, a.rect), keepRatio: a.image, label: annotationName(a) })));
    if (selected?.page === i) views[i]?.layer.select([selected.id], false);
    if (selected?.page === i) renderInspector();
  };

  const annotationName = (a: Annot) => ({ Square: t('pdf.tool.rectangle'), Circle: t('pdf.tool.ellipse'), Line: t('pdf.tool.line'), Ink: t('pdf.tool.pen'),
    Highlight: t('pdf.tool.highlight'), Underline: t('pdf.tool.underline'), StrikeOut: t('pdf.tool.strikeout'), Text: t('pdf.tool.note'),
    FreeText: t('pdf.tool.textbox'), Stamp: a.image ? t('pdf.sign') : t('pdf.stamp'), Link: t('pdf.link') } as Record<string, string>)[a.subtype] ?? a.subtype;

  // MARK: Refresh after an engine change
  const thumbs: { rail?: Rail } = {};
  const refresh = async (next: PdfState, pagesChanged = true) => {
    const countChanged = next.pages.length !== state.pages.length;
    const geometry = countChanged || next.pages.some((p, i) => JSON.stringify(p) !== JSON.stringify(state.pages[i]));
    state = next;
    everEdited = true;
    annots.clear();
    texts.clear();
    hits = []; hit = -1;
    selection = null;
    if (selected && !pagesChanged) { /* keep */ } else selected = null;
    if (pagesChanged) {
      snapshot = await call<Uint8Array>('pdfSave', handle, false);
      if (closed) return;
      await renderer.load(snapshot);
    }
    if (countChanged || geometry) buildPages(); else { layout(); views.forEach((v, i) => { v.drawn = -1; if (v.visible) showPage(i); }); }
    current = Math.min(current, state.pages.length - 1);
    if (countChanged) thumbs.rail?.refresh(state.pages.length);
    else for (let i = 0; i < state.pages.length; i++) thumbs.rail?.redraw(i);
    thumbs.rail?.select(current, false);
    updatePosition();
    renderInspector();
    searchCount.textContent = '';
    ctx.changed();
  };

  /** Engine work runs one task at a time, in the order it was asked for (an Undo pressed while a stroke is still
      being saved waits for it instead of being refused). */
  let queue: Promise<unknown> = Promise.resolve();
  const serial = <T>(task: () => Promise<T>): Promise<T> => {
    const next = queue.then(task, task);
    queue = next.catch(() => undefined);
    return next;
  };
  /** One engine command (one Undo step); redraws from the new snapshot. Call only inside `serial`. */
  const exec = async (command: Record<string, unknown>, data: Uint8Array = new Uint8Array()) => {
    const r = await json<{ state: PdfState; result: unknown }>('pdfCommand', handle, JSON.stringify(command), data);
    if (closed) return r.result;
    // A new edit ends any redo across replaced documents.
    if (!['undo', 'redo', 'select', 'bookmarkGo'].includes(command.op as string)) for (const h of future.splice(0)) call('pdfClose', h);
    await refresh(r.state, !['select', 'bookmarkGo'].includes(command.op as string));
    return r.result;
  };
  const run = (command: Record<string, unknown>, data?: Uint8Array) => serial(() => exec(command, data));
  const runEdit = async (command: Record<string, unknown>, data?: Uint8Array) => {
    if (!editable()) throw new Error(state.signed ? t('pdf.signedReadOnly') : t('pdf.readOnly'));
    return run(command, data);
  };

  const undo = () => serial(async () => {
    if (closed) return;
    if (state.canUndo) return exec({ op: 'undo' });
    if (!past.length) return;
    future.push(handle);
    handle = past.pop()!;
    await refresh(await json<PdfState>('pdfState', handle));
  });
  const redo = () => serial(async () => {
    if (closed) return;
    if (state.canRedo) return exec({ op: 'redo' });
    if (!future.length) return;
    past.push(handle);
    handle = future.pop()!;
    await refresh(await json<PdfState>('pdfState', handle));
  });
  /** Replaces the engine document with edited bytes (in-place text edits); Undo returns to the previous one. */
  const replaceDocument = async (bytes: Uint8Array) => {
    const r = await json<{ handle?: number }>('pdfOpen', bytes, '');
    if (!r.handle) throw new Error(t('files.failed'));
    past.push(handle);
    for (const h of future.splice(0)) call('pdfClose', h);
    if (past.length > 20) call('pdfClose', past.shift()!);
    handle = r.handle;
    await refresh(await json<PdfState>('pdfState', handle));
  };

  // MARK: Scrolling and the current page
  const position = el('input', { className: 'pdf-goto', inputMode: 'numeric', aria: { label: t('pdf.goTo') }, title: t('pdf.goTo') });
  const pageTotal = el('span', { className: 'pdf-position' });
  const updatePosition = () => {
    if (document.activeElement !== position) position.value = state.pageLabels?.[current] ?? String(current + 1);
    pageTotal.textContent = '/ ' + number(state.pages.length);
    previous.disabled = current === 0;
    nextPage.disabled = current + 1 >= state.pages.length;
  };
  const goTo = (i: number, smooth = false) => {
    current = Math.max(0, Math.min(state.pages.length - 1, i));
    views[current]?.root.scrollIntoView({ block: 'start', behavior: smooth ? 'smooth' : 'auto' });
    thumbs.rail?.select(current);
    updatePosition();
  };
  position.addEventListener('change', () => {
    const value = position.value.trim();
    const byLabel = state.pageLabels?.indexOf(value) ?? -1;
    const n = byLabel >= 0 ? byLabel : Number(value) - 1;
    if (Number.isInteger(n) && n >= 0 && n < state.pages.length) goTo(n); else updatePosition();
  });
  position.addEventListener('keydown', (e) => { if (e.key === 'Enter') position.dispatchEvent(new Event('change')); });
  const previous = tool('prev', t('pdf.previous'), () => goTo(current - 1));
  const nextPage = tool('next', t('pdf.next'), () => goTo(current + 1));
  stage.addEventListener('scroll', () => {
    const top = stage.getBoundingClientRect().top + stage.clientHeight / 3;
    let best = current;
    for (let i = 0; i < views.length; i++) {
      const r = views[i].root.getBoundingClientRect();
      if (r.top <= top && r.bottom >= top) { best = i; break; }
    }
    if (best !== current) { current = best; thumbs.rail?.select(current, false); updatePosition(); }
  }, { passive: true });
  new ResizeObserver(() => { if (zoom <= 0) layout(); }).observe(stage);

  // MARK: Zoom
  const LEVELS = [25, 50, 75, 100, 125, 150, 200, 300, 400];
  const zoomLabel = el('span', { className: 'zoom-label' });
  const setZoom = (z: number) => {
    const anchor = current;
    zoom = z;
    zoomLabel.textContent = z === 0 ? t('pdf.fitWidth') : z === -1 ? t('pdf.fitPage') : percent(z);
    layout();
    goTo(anchor);
  };
  const zoomStep = (d: number) => {
    const now = Math.round(scale * 100);
    const n = d > 0 ? LEVELS.find((z) => z > now) : [...LEVELS].reverse().find((z) => z < now);
    if (n) setZoom(n);
  };
  const zoomItems = (): MenuItem[] => [
    { label: t('menu.zoomIn'), icon: 'zoomIn', shortcut: shortcut('+'), run: () => zoomStep(1) },
    { label: t('menu.zoomOut'), icon: 'zoomOut', shortcut: shortcut('−'), run: () => zoomStep(-1) },
    SEP,
    { label: t('pdf.fitWidth'), radio: true, checked: zoom === 0, run: () => setZoom(0) },
    { label: t('pdf.fitPage'), radio: true, checked: zoom === -1, run: () => setZoom(-1) },
    ...LEVELS.map((z) => ({ label: percent(z), radio: true, checked: zoom === z, run: () => setZoom(z) })),
  ];
  // The status bar zoom: −, slider, +, and the zoom (a click fits the page width, the default view).
  const zoomControl = statusZoom({ levels: LEVELS, label: zoomLabel, current: () => scale * 100, set: (z) => setZoom(z),
    fit: () => setZoom(0), fitTitle: t('pdf.fitWidth') });
  zoomStatus = zoomControl;
  const zoomButton = zoomControl.element;
  zoomLabel.textContent = t('pdf.fitWidth');
  stage.addEventListener('wheel', (e) => {
    if (!e.ctrlKey && !e.metaKey) return;
    e.preventDefault();
    zoomStep(e.deltaY < 0 ? 1 : -1);
  }, { passive: false });

  // MARK: Page text (search, selection, copy)
  const pageText = (i: number) => {
    let p = texts.get(i);
    if (!p) {
      p = renderer.request<PageText>('text', { page: i });
      texts.set(i, p);
      p.catch(() => texts.delete(i));
    }
    return p;
  };
  const charAt = (text: PageText, x: number, y: number, nearest = true) => {
    let best = -1, bestD = Infinity;
    for (let k = 0; k < text.chars.length; k++) {
      const l = text.boxes[k * 4], r = text.boxes[k * 4 + 1], b = text.boxes[k * 4 + 2], tp = text.boxes[k * 4 + 3];
      if (l === 0 && r === 0 && b === 0 && tp === 0) continue;
      const dx = x < l ? l - x : x > r ? x - r : 0;
      const dy = y < b ? b - y : y > tp ? y - tp : 0;
      const d = dx + dy * 3;
      if (d < bestD) { bestD = d; best = k; if (d === 0) break; }
    }
    return nearest || bestD === 0 ? best : -1;
  };
  /** Line rectangles (PDF user space) covering characters start..end. */
  const runs = (text: PageText, start: number, end: number) => {
    const out: number[][] = [];
    let cur: number[] | null = null;
    for (let k = Math.min(start, end); k <= Math.max(start, end); k++) {
      const l = text.boxes[k * 4], r = text.boxes[k * 4 + 1], b = text.boxes[k * 4 + 2], tp = text.boxes[k * 4 + 3];
      if ((l === 0 && r === 0) || /\s/.test(text.chars[k])) continue;
      const mid = (b + tp) / 2;
      if (cur && Math.abs(mid - (cur[1] + cur[3]) / 2) < Math.max(2, (cur[3] - cur[1]) * 0.5) && l >= cur[0] - 2) {
        cur[0] = Math.min(cur[0], l); cur[1] = Math.min(cur[1], b); cur[2] = Math.max(cur[2], r); cur[3] = Math.max(cur[3], tp);
      } else { cur = [l, b, r, tp]; out.push(cur); }
    }
    return out;
  };
  const selectedText = async () => {
    if (!selection) return '';
    const text = await pageText(selection.page);
    return text.chars.slice(Math.min(selection.start, selection.end), Math.max(selection.start, selection.end) + 1)
      .replace(/\r\n|\r/g, '\n').replace(/￾/g, '').trim();
  };
  const drawMarks = async (i: number) => {
    const v = views[i];
    if (!v) return;
    const nodes: HTMLElement[] = [];
    const wanted = (selection?.page === i) || hits.some((h) => h.page === i);
    if (wanted) {
      const text = await pageText(i);
      const p = pageInfo(i);
      const add = (r: number[], cls: string) => {
        const b = rectToBox(p, r);
        nodes.push(el('span', { className: cls, style: css(`left:${b.x * scale}px;top:${b.y * scale}px;width:${b.w * scale}px;height:${b.h * scale}px`) }));
      };
      hits.forEach((h, k) => { if (h.page === i) runs(text, h.start, h.end).forEach((r) => add(r, k === hit ? 'pdf-hit current' : 'pdf-hit')); });
      if (selection?.page === i) runs(text, selection.start, selection.end).forEach((r) => add(r, 'pdf-selection'));
    }
    v.marks.replaceChildren(...nodes);
  };
  const clearSelection = () => {
    const page = selection?.page;
    selection = null;
    if (page !== undefined) drawMarks(page);
  };
  const copyText = async () => {
    const text = await selectedText();
    if (!text) return;
    await navigator.clipboard.writeText(text);
    notify(t('pdf.copied'));
  };
  const onCopy = (e: ClipboardEvent) => {
    if (!selection || !stage.isConnected || (e.target as HTMLElement | null)?.closest?.('input, textarea')) return;
    const page = selection.page;
    const sel = selection;
    const cached = texts.get(page);
    if (!cached) return;
    e.preventDefault();
    cached.then((text) => text.chars.slice(Math.min(sel.start, sel.end), Math.max(sel.start, sel.end) + 1).replace(/\r\n|\r/g, '\n'))
      .then((value) => navigator.clipboard.writeText(value)).catch(() => {});
  };
  document.addEventListener('copy', onCopy);

  // MARK: Search
  const searchInput = el('input', { type: 'search', className: 'pdf-search', placeholder: t('pdf.search'), aria: { label: t('pdf.search') } });
  const searchCount = el('span', { className: 'pdf-search-count', aria: { live: 'polite' } });
  let searchFor = '';
  const search = async (query: string) => {
    const old = new Set(hits.map((h) => h.page));
    hits = []; hit = -1; searchFor = query;
    old.forEach((p) => drawMarks(p));
    if (!query.trim()) { searchCount.textContent = ''; return; }
    const needle = query.toLocaleLowerCase();
    for (let i = 0; i < state.pages.length; i++) {
      const text = await pageText(i);
      if (closed || searchFor !== query) return;
      const hay = text.chars.toLocaleLowerCase();
      for (let at = hay.indexOf(needle); at >= 0; at = hay.indexOf(needle, at + needle.length)) hits.push({ page: i, start: at, end: at + needle.length - 1 });
      if (hits.length && hit < 0) { hit = hits.findIndex((h) => h.page >= current); if (hit < 0) hit = 0; showHit(); }
      searchCount.textContent = hits.length ? `${hit + 1} / ${hits.length}` : (i + 1 < state.pages.length ? '…' : t('pdf.noMatches'));
      if (hits.some((h) => h.page === i)) drawMarks(i);
    }
    searchCount.textContent = hits.length ? `${hit + 1} / ${hits.length}` : t('pdf.noMatches');
  };
  const showHit = async () => {
    const h = hits[hit];
    if (!h) return;
    const pages = new Set(hits.map((x) => x.page));
    pages.forEach((p) => drawMarks(p));
    const text = await pageText(h.page);
    const r = runs(text, h.start, h.end)[0];
    current = h.page;
    updatePosition();
    thumbs.rail?.select(current);
    const v = views[h.page];
    if (r && v) {
      const b = rectToBox(pageInfo(h.page), r);
      stage.scrollTo({ top: v.root.offsetTop + b.y * scale - stage.clientHeight / 3, left: Math.max(0, v.root.offsetLeft + b.x * scale - stage.clientWidth / 2) });
    }
    searchCount.textContent = `${hit + 1} / ${hits.length}`;
  };
  const stepHit = (d: number) => { if (!hits.length) return; hit = (hit + d + hits.length) % hits.length; showHit(); };
  searchInput.addEventListener('keydown', (e) => {
    if (e.key !== 'Enter') return;
    e.preventDefault();
    if (searchInput.value === searchFor && hits.length) stepHit(e.shiftKey ? -1 : 1); else search(searchInput.value);
  });
  searchInput.addEventListener('search', () => { if (!searchInput.value) search(''); });

  // MARK: Pointer tools on the page
  const draftBox = (i: number, b: Box | null, kind: string) => {
    const v = views[i];
    if (!b) { v.draft.replaceChildren(); return; }
    v.draft.replaceChildren(el('span', { className: `pdf-draft-box ${kind}`,
      style: css(`left:${b.x * scale}px;top:${b.y * scale}px;width:${b.w * scale}px;height:${b.h * scale}px;--ink:${hex(kind === 'redact' ? [0, 0, 0] : colour)}`) }));
  };
  const drag = (i: number, e: PointerEvent, move: (p: { x: number; y: number }) => void, done: (p: { x: number; y: number }) => unknown) => {
    const layer = views[i].layer;
    layer.element.setPointerCapture(e.pointerId);
    const onMove = (ev: PointerEvent) => move(layer.point(ev));
    const onUp = (ev: PointerEvent) => {
      layer.element.removeEventListener('pointermove', onMove);
      layer.element.removeEventListener('pointerup', onUp);
      layer.element.removeEventListener('pointercancel', onUp);
      attempt(() => done(layer.point(ev)));
    };
    layer.element.addEventListener('pointermove', onMove);
    layer.element.addEventListener('pointerup', onUp);
    layer.element.addEventListener('pointercancel', onUp);
  };
  const boxOf = (a: { x: number; y: number }, b: { x: number; y: number }): Box =>
    ({ x: Math.min(a.x, b.x), y: Math.min(a.y, b.y), w: Math.abs(b.x - a.x), h: Math.abs(b.y - a.y) });

  /** A press on the page outside annotation boxes: text selection, drawing, notes, text edits. */
  const background = (i: number, start: { x: number; y: number }, e: PointerEvent): boolean => {
    current = i;
    updatePosition();
    thumbs.rail?.select(i, false);
    const p = pageInfo(i);
    if (activeTool === 'select' || activeTool === 'highlight' || activeTool === 'underline' || activeTool === 'strikeout') {
      for (const v of views) v.layer.select([], false);
      if (selected) { selected = null; renderInspector(); }
      const textReady = pageText(i);
      const anchorPoint = toPdf(p, start.x, start.y);
      clearSelection();
      let anchor = -1;
      textReady.then((text) => { anchor = charAt(text, anchorPoint[0], anchorPoint[1], false); });
      drag(i, e, async (pt) => {
        const text = await textReady;
        if (anchor < 0) anchor = charAt(text, anchorPoint[0], anchorPoint[1]);
        const [x, y] = toPdf(p, pt.x, pt.y);
        const end = charAt(text, x, y);
        if (anchor < 0 || end < 0) return;
        selection = { page: i, start: anchor, end };
        drawMarks(i);
      }, async () => {
        if (selection && activeTool !== 'select') await markSelection(activeTool);
        renderInspector();
      });
      return true;
    }
    if (!editable()) { notify(state.signed ? t('pdf.signedReadOnly') : t('pdf.readOnly'), 'warn'); return true; }
    if (activeTool === 'pen') {
      const points: [number, number][] = [[start.x, start.y]];
      const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
      const path = document.createElementNS('http://www.w3.org/2000/svg', 'polyline');
      svg.setAttribute('class', 'pdf-ink-draft');
      path.setAttribute('stroke', hex(colour));
      path.setAttribute('stroke-width', String(lineWidth * scale));
      svg.append(path);
      views[i].draft.replaceChildren(svg);
      drag(i, e, (pt) => {
        points.push([pt.x, pt.y]);
        path.setAttribute('points', points.map(([x, y]) => `${x * scale},${y * scale}`).join(' '));
      }, async () => {
        views[i].draft.replaceChildren();
        if (points.length < 2) return;
        await runEdit({ op: 'ink', page: i, points: points.map(([x, y]) => toPdf(p, x, y)), style: styleFor('pen') });
      });
      return true;
    }
    if (activeTool === 'note') {
      attempt(async () => {
        const values = await formDialog(t('pdf.tool.note'), [{ key: 'text', label: t('pdf.noteText'), type: 'textarea' }], t('common.done'),
          { check: (v) => (v.text.trim() ? null : t('pdf.enterText')) });
        if (!values) return;
        const size = 22;
        const b = { x: Math.min(start.x, viewSize(p).w - size), y: Math.min(start.y, viewSize(p).h - size), w: size, h: size };
        await runEdit({ op: 'annotate', page: i, kind: 'note', rect: boxToRect(p, b), text: values.text });
      });
      return true;
    }
    if (activeTool === 'edittext') { attempt(() => editTextAt(i, start)); return true; }
    // Rectangle-like tools.
    let end = start;
    drag(i, e, (pt) => {
      end = pt;
      if (activeTool === 'line' || activeTool === 'arrow') {
        const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
        svg.setAttribute('class', 'pdf-ink-draft');
        const line = document.createElementNS('http://www.w3.org/2000/svg', 'line');
        line.setAttribute('x1', String(start.x * scale)); line.setAttribute('y1', String(start.y * scale));
        line.setAttribute('x2', String(pt.x * scale)); line.setAttribute('y2', String(pt.y * scale));
        line.setAttribute('stroke', hex(colour)); line.setAttribute('stroke-width', String(lineWidth * scale));
        svg.append(line);
        views[i].draft.replaceChildren(svg);
      } else draftBox(i, boxOf(start, pt), activeTool);
    }, async () => {
      views[i].draft.replaceChildren();
      const b = boxOf(start, end);
      if (Math.hypot(b.w, b.h) < 4) {
        if (activeTool === 'textbox') { b.w = 160; b.h = 32; } else return;
      }
      if (activeTool === 'line') {
        const [x0, y0] = toPdf(p, start.x, start.y), [x1, y1] = toPdf(p, end.x, end.y);
        // A line keeps its direction in the rectangle's corner order.
        await runEdit({ op: 'annotate', page: i, kind: 'line', rect: [x0, y0, x1, y1], style: styleFor('line') });
      } else if (activeTool === 'arrow') {
        const a = Math.atan2(end.y - start.y, end.x - start.x), head = Math.max(8, lineWidth * 4);
        const wing = (d: number): [number, number] => [end.x - head * Math.cos(a + d), end.y - head * Math.sin(a + d)];
        const pts = [[start.x, start.y], [end.x, end.y], wing(0.45), [end.x, end.y], wing(-0.45)];
        await runEdit({ op: 'ink', page: i, points: pts.map(([x, y]) => toPdf(p, x, y)), style: styleFor('arrow') });
      } else if (activeTool === 'rectangle' || activeTool === 'ellipse' || activeTool === 'whiteout') {
        await runEdit({ op: 'annotate', page: i, kind: activeTool === 'ellipse' ? 'ellipse' : 'rectangle', rect: boxToRect(p, b), style: styleFor(activeTool) });
      } else if (activeTool === 'textbox') {
        const values = await formDialog(t('pdf.tool.textbox'), [{ key: 'text', label: t('pdf.boxText'), type: 'textarea' }], t('common.done'),
          { check: (v) => (v.text.trim() ? null : t('pdf.enterText')) });
        if (values) await runEdit({ op: 'annotate', page: i, kind: 'freetext', rect: boxToRect(p, b), text: values.text });
      } else if (activeTool === 'redact') {
        await redact(i, b);
      }
    });
    return true;
  };

  const markSelection = async (kind: Tool) => {
    if (!selection) return;
    const text = await pageText(selection.page);
    const quads = runs(text, selection.start, selection.end);
    if (!quads.length) return;
    const page = selection.page;
    clearSelection();
    await runEdit({ op: 'markup', page, kind, quads, style: styleFor(kind) });
  };

  // MARK: Annotation editing through the object layer
  const layerChange = async (i: number, changes: { id: string; box: Box }[], phase: ChangePhase) => {
    if (phase !== 'commit') return;
    const p = pageInfo(i);
    const list = annots.get(i) ?? [];
    for (const c of changes) {
      const a = list.find((x) => x.id === c.id);
      if (!a) continue;
      const old = rectToBox(p, a.rect);
      const resized = Math.abs(old.w - c.box.w) > 0.5 || Math.abs(old.h - c.box.h) > 0.5;
      if (resized && a.new) await runEdit({ op: 'resizeAnnotation', id: a.id, rect: boxToRect(p, c.box) });
      else {
        if (resized) notify(t('pdf.resizeExisting'));
        const [x0, y0] = toPdf(p, old.x, old.y), [x1, y1] = toPdf(p, c.box.x, c.box.y);
        await runEdit({ op: 'moveAnnotation', id: a.id, dx: x1 - x0, dy: y1 - y0 });
      }
    }
    if (changes.length === 1) { selected = { page: i, id: changes[0].id }; }
  };
  const deleteAnnotations = async (i: number, ids: string[]) => {
    // Delete from the highest session index down so earlier indices stay valid.
    const order = [...ids].sort((a, b) => (a[0] === 'n' && b[0] === 'n' ? Number(b.slice(1)) - Number(a.slice(1)) : 0));
    for (const id of order) await runEdit({ op: 'deleteAnnotation', id });
    selected = null;
    renderInspector();
    void i;
  };
  const openAnnotation = async (i: number, id: string) => {
    const a = annots.get(i)?.find((x) => x.id === id);
    if (!a || !['Text', 'FreeText'].includes(a.subtype)) return;
    const values = await formDialog(annotationName(a), [{ key: 'text', label: t('pdf.noteText'), type: 'textarea', value: a.contents }], t('common.done'),
      { check: (v) => (v.text.trim() ? null : t('pdf.enterText')) });
    if (values && values.text !== a.contents) await runEdit({ op: 'noteText', id, text: values.text });
  };
  const selectedAnnot = () => (selected ? annots.get(selected.page)?.find((a) => a.id === selected!.id) ?? null : null);

  // MARK: Signatures and stamps
  const placeMark = async (mark: Mark, page = current) => {
    if (!editable()) throw new Error(state.signed ? t('pdf.signedReadOnly') : t('pdf.readOnly'));
    const p = pageInfo(page);
    const size = viewSize(p);
    let w = mark.widthMm * MM, h = mark.heightMm * MM;
    const fit = Math.min(1, (size.w * 0.8) / w, (size.h * 0.8) / h);
    w *= fit; h *= fit;
    // Centre of the visible part of the page.
    const v = views[page];
    const r = v.root.getBoundingClientRect(), s = stage.getBoundingClientRect();
    const cx = ((Math.max(r.left, s.left) + Math.min(r.right, s.right)) / 2 - r.left) / scale;
    const cy = ((Math.max(r.top, s.top) + Math.min(r.bottom, s.bottom)) / 2 - r.top) / scale;
    const b = { x: Math.max(0, Math.min(size.w - w, cx - w / 2)), y: Math.max(0, Math.min(size.h - h, cy - h / 2)), w, h };
    // 600 dpi at the placed size: sharp in print, with room to enlarge the frame afterwards.
    const id = await serial(async () => {
      const { width, height, rgba } = await pngPixels(mark.png, Math.ceil(w / 72 * 300 * 2), Math.ceil(h / 72 * 300 * 2));
      return await exec({ op: 'imageStamp', page, rect: boxToRect(p, b), width, height }, rgba) as string;
    });
    selected = { page, id };
    await loadAnnotations(page);
    views[page].layer.select([id], false);
    views[page].layer.element.focus({ preventScroll: true });
    setTool('select');
    renderInspector();
    return id;
  };
  const sign = async (start?: 'library' | 'signature' | 'stamp') => {
    if (!editable()) throw new Error(state.signed ? t('pdf.signedReadOnly') : t('pdf.readOnly'));
    const mark = await chooseMark({ start });
    if (mark) await placeMark(mark);
  };

  // MARK: Forms on the page
  const drawForms = (i: number) => {
    const v = views[i];
    if (!v) return;
    const p = pageInfo(i);
    v.forms.replaceChildren(...state.widgets.filter((w) => w.page === i).map((w) => {
      const b = rectToBox(p, w.rect);
      const style = css(`left:${b.x * scale}px;top:${b.y * scale}px;width:${b.w * scale}px;height:${b.h * scale}px;font-size:${Math.max(8, Math.min(16, b.h * scale * 0.62))}px`);
      const commit = (value: string) => attempt(() => runEdit({ op: 'formValue', name: w.name, value }));
      const label = w.name;
      if (w.kind === 'checkbox' || w.kind === 'radio') {
        const on = w.options[0] ?? 'Yes';
        const box = el('input', { type: w.kind === 'radio' ? 'radio' : 'checkbox', className: 'pdf-field', checked: w.value === on, style, title: label, aria: { label } });
        box.disabled = !editable();
        box.addEventListener('change', () => commit(box.checked ? on : 'Off'));
        return box;
      }
      if (w.kind === 'choice' || w.kind === 'multi-choice') {
        const values = w.value.split(',');
        const select = el('select', { className: 'pdf-field', style, title: label, aria: { label }, multiple: w.kind === 'multi-choice' },
          ...(w.kind === 'choice' ? [el('option', { value: '', textContent: '' })] : []),
          ...w.options.map((o) => el('option', { value: o, textContent: o, selected: values.includes(o) })));
        select.disabled = !editable();
        select.addEventListener('change', () => commit([...select.selectedOptions].map((o) => o.value).join(',')));
        return select;
      }
      const input = w.multiline ? el('textarea', { className: 'pdf-field', value: w.value, style, title: label, aria: { label }, dir: 'auto' })
        : el('input', { className: 'pdf-field', value: w.value, style, title: label, aria: { label }, dir: 'auto' });
      input.readOnly = !editable();
      input.addEventListener('change', () => { if (input.value !== w.value) commit(input.value); });
      return input;
    }));
  };

  // MARK: Text editing in place (PDFium)
  const editTextAt = async (i: number, point: { x: number; y: number }) => {
    const p = pageInfo(i);
    const [x, y] = toPdf(p, point.x, point.y);
    const hitText = await renderer.request<{ found: boolean; index?: number; text?: string; bounds?: number[]; nested?: boolean }>('objectAt', { page: i, x, y });
    if (!hitText.found) { notify(hitText.nested ? t('pdf.textNested') : t('pdf.noTextHere'), 'warn'); return; }
    const b = hitText.bounds ? rectToBox(p, [hitText.bounds[0], hitText.bounds[1], hitText.bounds[2], hitText.bounds[3]]) : { x: point.x, y: point.y, w: 120, h: 16 };
    const input = el('input', { className: 'pdf-text-edit', value: hitText.text ?? '', dir: 'auto',
      // Stay inside the page: a box running past its edge would scroll the whole column sideways.
      style: css(`left:${Math.max(0, b.x * scale - 4)}px;top:${b.y * scale - 3}px;`
        + `width:${Math.min(viewSize(p).w * scale - Math.max(0, b.x * scale - 4), Math.max(80, b.w * scale + 16))}px;`
        + `height:${Math.max(18, b.h * scale + 6)}px;font-size:${Math.max(10, b.h * scale * 0.8)}px`),
      aria: { label: t('pdf.tool.edittext') } });
    views[i].draft.replaceChildren(input);
    input.focus();
    input.select();
    let finished = false;
    const finish = async (apply: boolean) => {
      if (finished) return;
      finished = true;
      views[i].draft.replaceChildren();
      if (!apply || input.value === hitText.text) return;
      await applyTextEdit(i, hitText.index!, hitText.text!, input.value);
    };
    input.addEventListener('keydown', (e) => {
      if (e.key === 'Enter') { e.preventDefault(); attempt(() => finish(true)); }
      if (e.key === 'Escape') { e.preventDefault(); attempt(() => finish(false)); }
    });
    input.addEventListener('blur', () => attempt(() => finish(true)));
  };
  const applyTextEdit = async (i: number, index: number, original: string, text: string) => {
    if (!editable()) throw new Error(t('pdf.readOnly'));
    return serial(async () => {
      let result: { bytes: Uint8Array };
      try {
        result = await renderer.request<{ bytes: Uint8Array }>('editText', { page: i, index, original, text });
      } catch (error) {
        await renderer.load(snapshot);
        if (!message(error).startsWith('FONT:')) throw error;
        // The original font lacks these characters: recreate the text in Noto Sans at the same place and size.
        if (!await ask(t('pdf.fontFallback'), t('pdf.useFallback'))) return;
        const font = await fontFile('suite/pack/noto-sans-regular.ttf');
        try {
          result = await renderer.request<{ bytes: Uint8Array }>('editText', { page: i, index, original, text, font });
        } catch (again) {
          await renderer.load(snapshot);
          throw new Error(message(again).replace(/^FONT: /, ''));
        }
      }
      await replaceDocument(result.bytes);
    });
  };

  // MARK: Redaction
  const redact = async (i: number, b: Box) => {
    if (!state.canRedact) throw new Error(t('pdf.redactUnavailable'));
    if (annots.get(i)?.length) throw new Error(t('pdf.redactAnnotations'));
    if (!await ask(t('pdf.redactConfirm', { page: i + 1 }), t('pdf.redact'))) return;
    if (!editable()) throw new Error(t('pdf.readOnly'));
    // Render and redact as one queued task, so a Download pressed meanwhile waits for the redacted page.
    await serial(async () => {
      const p = viewSize(pageInfo(i));
      const r = await renderer.request<{ width: number; height: number; pixels: Uint8Array }>('render',
        { page: i, width: Math.min(4000, p.w * 3), annotations: false, maxPixels: 3_900_000 });
      const k = r.width / p.w;
      try {
        await exec({ op: 'redact', page: i, width: r.width, height: r.height,
          rect: [Math.floor(b.x * k), Math.floor(b.y * k), Math.ceil((b.x + b.w) * k), Math.ceil((b.y + b.h) * k)] }, r.pixels);
      } catch (error) {
        // The core refuses when the page's fonts, images or content are also used elsewhere in the file.
        throw /also drawn on another page or still referenced/.test(message(error)) ? new Error(t('pdf.redactShared')) : error;
      }
    });
    notify(t('pdf.redacted'));
  };

  // MARK: Page commands
  const rotate = (degrees: number, page = current) => runEdit({ op: 'rotate', page, degrees });
  const deletePage = async (page = current) => {
    if (state.pages.length < 2) throw new Error(t('pdf.lastPage'));
    await runEdit({ op: 'deletePage', page });
  };
  const insertBlank = (after = current) => runEdit({ op: 'insertBlank', after });
  const movePage = async (from: number, to: number) => { await runEdit({ op: 'movePage', from, to }); current = to; goTo(to); };
  const insertPdf = async (after = current) => {
    const [picked] = await pickFiles('.pdf,application/pdf', false);
    if (!picked) return;
    await runEdit({ op: 'insertPdf', after, name: picked.name }, new Uint8Array(await picked.arrayBuffer()));
    notify(t('pdf.inserted', { name: picked.name }));
  };
  const extract = async (pages?: number[]) => {
    if (!pages) {
      const values = await formDialog(t('pdf.extract'), [{ key: 'pages', label: t('pdf.pageRange'), value: String(current + 1), hint: t('pdf.rangeHint') }],
        t('editor.download'), { check: (v) => { try { parsePages(v.pages, state.pages.length); return null; } catch (e) { return message(e); } } });
      if (!values) return;
      pages = parsePages(values.pages, state.pages.length);
    }
    await queue;
    const bytes = await call<Uint8Array>('pdfExtract', handle, JSON.stringify(pages));
    download(bytes, `${ctx.stem()}-${pages.length === 1 ? pages[0] + 1 : 'pages'}.pdf`, MIME.pdf);
  };
  const crop = async (page = current) => {
    const values = await formDialog(t('pdf.crop'), [
      { key: 'left', label: t('pdf.left'), type: 'number', value: 10 }, { key: 'top', label: t('pdf.top'), type: 'number', value: 10 },
      { key: 'right', label: t('pdf.right'), type: 'number', value: 10 }, { key: 'bottom', label: t('pdf.bottom'), type: 'number', value: 10 },
      { key: 'all', label: t('pdf.allPages'), type: 'checkbox', value: false }], t('pdf.crop'), { intro: t('pdf.cropText') });
    if (!values) return;
    const m = ['left', 'top', 'right', 'bottom'].map((k) => Math.max(0, Number(values[k]) || 0) * MM);
    const pages = values.all === 'true' ? state.pages.map((_, i) => i) : [page];
    for (const i of pages) {
      const p = pageInfo(i);
      const size = viewSize(p);
      if (m[0] + m[2] >= size.w - 10 || m[1] + m[3] >= size.h - 10) throw new Error(t('pdf.cropTooLarge'));
      await runEdit({ op: 'crop', page: i, rect: boxToRect(p, { x: m[0], y: m[1], w: size.w - m[0] - m[2], h: size.h - m[1] - m[3] }) });
    }
  };
  const combine = async () => {
    const files = await pickFiles('.pdf,application/pdf', true);
    if (!files.length) return;
    await queue;
    const parts = [{ name: ctx.stem() + '.pdf', bytes: await call<Uint8Array>('pdfSave', handle, false) },
      ...await Promise.all(files.map(async (f) => ({ name: f.name, bytes: new Uint8Array(await f.arrayBuffer()) })))];
    const data = new Uint8Array(parts.reduce((n, p) => n + p.bytes.length, 0));
    let at = 0;
    for (const p of parts) { data.set(p.bytes, at); at += p.bytes.length; }
    const merged = await call<Uint8Array>('pdfMerge', data, JSON.stringify(parts.map((p) => ({ name: p.name, length: p.bytes.length }))));
    notify(t('pdf.combined', { count: parts.length }));
    await openFile({ name: `${ctx.stem()}-combined.pdf`, bytes: merged }, fileAppFor('x.pdf'));
  };
  const decorate = async (kind: 'watermark' | 'headerFooter' | 'pageNumbers') => {
    const pages: Field = { key: 'pages', label: t('pdf.pageRange'), value: '', hint: t('pdf.rangeAll') };
    const check = (v: Record<string, string>) => { if (!v.pages.trim()) return null; try { parsePages(v.pages, state.pages.length); return null; } catch (e) { return message(e); } };
    const range = (v: Record<string, string>) => (v.pages.trim() ? parsePages(v.pages, state.pages.length) : null);
    if (kind === 'watermark') {
      const v = await formDialog(t('pdf.watermark'), [{ key: 'text', label: t('pdf.watermarkText'), value: t('pdf.watermarkDefault') },
        { key: 'size', label: t('pdf.fontSize'), type: 'number', value: 72 }, { key: 'opacity', label: t('pdf.opacity'), type: 'number', value: 25 },
        { key: 'degrees', label: t('pdf.angle'), type: 'number', value: 45 }, { key: 'color', label: t('kit.colour'), type: 'colour', value: '#d21923' }, pages],
      t('pdf.add'), { check: (v) => (v.text.trim() ? check(v) : t('pdf.enterText')) });
      if (v) await runEdit({ op: 'watermark', pages: range(v), text: v.text, size: Number(v.size) || 72, opacity: Math.min(1, Math.max(0.02, Number(v.opacity) / 100)),
        degrees: Number(v.degrees) || 0, color: unhex(v.color) });
    } else if (kind === 'pageNumbers') {
      const v = await formDialog(t('pdf.pageNumbers'), [
        { key: 'slot', label: t('pdf.position'), type: 'select', value: '4', options: [['3', t('pdf.slot.bottomLeft')], ['4', t('pdf.slot.bottomCenter')], ['5', t('pdf.slot.bottomRight')],
          ['0', t('pdf.slot.topLeft')], ['1', t('pdf.slot.topCenter')], ['2', t('pdf.slot.topRight')]] },
        { key: 'format', label: t('pdf.numberFormat'), type: 'select', value: 'plain', options: [['plain', '1'], ['pageOfTotal', t('pdf.pageOfTotal')], ['dashes', '– 1 –']] },
        { key: 'start', label: t('pdf.startAt'), type: 'number', value: 1 }, { key: 'skipFirst', label: t('pdf.skipFirst'), type: 'checkbox', value: false }, pages],
      t('pdf.add'), { check });
      if (v) await runEdit({ op: 'pageNumbers', pages: range(v), slot: Number(v.slot), format: v.format, start: Math.max(1, Number(v.start) || 1), skipFirst: v.skipFirst === 'true' });
    } else {
      const slots = ['topLeft', 'topCenter', 'topRight', 'bottomLeft', 'bottomCenter', 'bottomRight'];
      const v = await formDialog(t('pdf.headerFooter'), [...slots.map((s) => ({ key: s, label: t(`pdf.slot.${s}`), value: s === 'bottomCenter' ? '<<page>> / <<pages>>' : '' })),
        { key: 'size', label: t('pdf.fontSize'), type: 'number', value: 10 }, pages], t('pdf.add'), { intro: t('pdf.headerTokens'), check });
      if (v) await runEdit({ op: 'headerFooter', pages: range(v), texts: slots.map((s) => v[s]), size: Number(v.size) || 10,
        fileName: ctx.stem() + '.pdf', date: new Date().toLocaleDateString() });
    }
  };
  const removeDecorations = async () => {
    const kinds = Object.entries(state.decorations).filter(([, on]) => on).map(([k]) => k);
    if (kinds.length) await runEdit({ op: 'removeDecorations', kinds });
  };
  const protect = async () => {
    const v = await formDialog(t('pdf.protect'), [{ key: 'password', label: t('pdf.password'), type: 'password' }, { key: 'repeat', label: t('pdf.repeatPassword'), type: 'password' }],
      t('editor.download'), { intro: t('pdf.protectText'), check: (v) => (v.password.length < 4 ? t('pdf.passwordShort') : v.password !== v.repeat ? t('pdf.passwordMismatch') : null) });
    if (!v) return;
    await queue;
    const bytes = await call<Uint8Array>('pdfSaveEncrypted', handle, v.password);
    download(bytes, `${ctx.stem()}-protected.pdf`, MIME.pdf);
  };
  const compress = async () => {
    const before = snapshot.length;
    await runEdit({ op: 'compress' });
    notify(t('pdf.compressed', { before: bytesText(before), after: bytesText(snapshot.length) }));
  };
  const pageLabels = async () => {
    const v = await formDialog(t('pdf.pageLabels'), [
      { key: 'pages', label: t('pdf.pageRange'), value: `1-${state.pages.length}` },
      { key: 'style', label: t('pdf.numberFormat'), type: 'select', value: 'decimal', options: [['decimal', '1, 2, 3'], ['lowerRoman', 'i, ii, iii'], ['upperRoman', 'I, II, III'],
        ['lowerLetters', 'a, b, c'], ['upperLetters', 'A, B, C'], ['prefixOnly', t('pdf.prefixOnly')]] },
      { key: 'prefix', label: t('pdf.prefix'), value: '' }, { key: 'start', label: t('pdf.startAt'), type: 'number', value: 1 }], t('common.done'),
    { check: (v) => { try { parsePages(v.pages, state.pages.length); return null; } catch (e) { return message(e); } } });
    if (!v) return;
    const pages = parsePages(v.pages, state.pages.length);
    await runEdit({ op: 'pageLabels', first: Math.min(...pages), last: Math.max(...pages), style: v.style, prefix: v.prefix, start: Math.max(1, Number(v.start) || 1) });
  };
  const addBookmark = async () => {
    const v = await formDialog(t('pdf.addBookmark'), [{ key: 'title', label: t('pdf.bookmarkTitle'), value: `${t('pdf.page')} ${current + 1}` }], t('pdf.add'),
      { check: (v) => (v.title.trim() ? null : t('pdf.enterText')) });
    if (v) await runEdit({ op: 'bookmarkAdd', page: current, title: v.title.trim() });
  };
  const addAttachment = async () => {
    const [picked] = await pickFiles('', false);
    if (picked) await runEdit({ op: 'attachmentAdd', name: picked.name }, new Uint8Array(await picked.arrayBuffer()));
  };
  const certificateSign = async () => {
    if (state.signed) throw new Error(t('pdf.alreadySigned'));
    await queue;
    const signed = await signWithCertificate(handle, current, ctx.stem());
    if (signed) download(signed, `${ctx.stem()}-signed.pdf`, MIME.pdf);
  };

  // MARK: Tool strip
  const toolButtons = new Map<Tool, HTMLButtonElement>();
  const toolButton = (id: Tool, iconName: string) => {
    const label = t(`pdf.tool.${id}`);
    const b = el('button', { type: 'button', className: 'tool', title: label, aria: { label, pressed: String(activeTool === id) }, dataset: { tool: id } }, icon(iconName));
    b.addEventListener('click', () => {
      if ((id === 'highlight' || id === 'underline' || id === 'strikeout') && selection) { attempt(() => markSelection(id)); return; }
      setTool(activeTool === id && id !== 'select' ? 'select' : id);
    });
    toolButtons.set(id, b);
    return b;
  };
  const setTool = (id: Tool) => {
    if (id !== 'select' && !['highlight', 'underline', 'strikeout'].includes(id) && !editable()) { notify(state.signed ? t('pdf.signedReadOnly') : t('pdf.readOnly'), 'warn'); id = 'select'; }
    // Redaction rebuilds the page as an image, which the core does only without bookmarks or form fields to remap.
    if (id === 'redact' && !state.canRedact) { notify(t('pdf.redactUnavailable'), 'warn'); id = 'select'; }
    activeTool = id;
    for (const [k, b] of toolButtons) b.setAttribute('aria-pressed', String(k === id));
    stage.dataset.tool = id;
    if (id !== 'select') for (const v of views) v.layer.select([], false);
  };
  const colourControl = colorButton({ icon: 'pen', label: t('pdf.inkColour'), value: hex(colour), onChange: (v) => { if (v) colour = unhex(v); restyleSelection(); } });
  const markControl = colorButton({ icon: 'highlighter', label: t('pdf.markColour'), value: hex(markColour), onChange: (v) => { if (v) markColour = unhex(v); } });
  const widthControl = stepper({ value: lineWidth, min: 0.5, max: 24, step: 0.5, label: t('pdf.lineWidth'), onChange: (v) => { lineWidth = v; restyleSelection(); } });
  const restyleSelection = () => {
    const a = selectedAnnot();
    if (!a?.new || !a.style || a.image) return;
    attempt(() => runEdit({ op: 'styleAnnotation', id: a.id, style: { ...a.style!, stroke: a.subtype === 'Highlight' ? markColour : colour, width: lineWidth } }));
  };
  const undoButton = tool('undo', t('edit.undo'), () => undo());
  const redoButton = tool('redo', t('edit.redo'), () => redo());
  const signButton = tool('sign', t('pdf.sign'), () => sign(), t('pdf.sign'));
  signButton.classList.add('pdf-sign-button');

  // MARK: Thumbnails
  const first = viewSize(state.pages[0]);
  const rail = thumbRail({
    count: state.pages.length, selected: 0, label: t('pdf.page'), aspect: first.w / first.h,
    render: (i, into) => {
      const generation = renderer.generation;
      renderer.request<{ width: number; height: number; pixels: Uint8Array }>('render', { page: i, width: Math.round(150 * devicePixelRatio) }).then((r) => {
        if (closed || generation !== renderer.generation) return;
        const c = el('canvas', { width: r.width, height: r.height, className: 'pdf-thumb' });
        c.getContext('2d')!.putImageData(new ImageData(new Uint8ClampedArray(r.pixels.buffer as ArrayBuffer), r.width, r.height), 0, 0);
        into.replaceChildren(c);
      }).catch(() => {});
    },
    onSelect: (i) => goTo(i),
    onMove: (from, to) => attempt(() => movePage(from, to)),
    menu: (i, anchor) => { goTo(i); showMenu(pageMenu(i), anchor); },
  });
  thumbs.rail = rail;
  const pageMenu = (i: number): MenuItem[] => [
    { label: t('pdf.rotateLeft'), icon: 'undo', disabled: !editable(), run: () => rotate(-90, i) },
    { label: t('pdf.rotateRight'), icon: 'refresh', disabled: !editable(), run: () => rotate(90, i) },
    SEP,
    { label: t('pdf.insertBlank'), icon: 'newFile', disabled: !editable(), run: () => insertBlank(i) },
    { label: t('pdf.insertPdf'), icon: 'file', disabled: !editable(), run: () => insertPdf(i) },
    { label: t('pdf.crop'), icon: 'crop', disabled: !editable(), run: () => crop(i) },
    SEP,
    { label: t('pdf.extractThis'), icon: 'download', run: () => extract([i]) },
    { label: t('pdf.deletePage'), icon: 'close', disabled: !editable() || state.pages.length < 2, run: () => deletePage(i) },
  ];

  // MARK: Inspector
  const inspector = el('div', { className: 'pdf-inspector' });
  const renderInspector = () => {
    if (closed) return;
    undoButton.disabled = !state.canUndo && !past.length;
    redoButton.disabled = !state.canRedo && !future.length;
    const a = selectedAnnot();
    const parts: HTMLElement[] = [];
    if (a && selected) {
      const p = pageInfo(selected.page);
      const box = rectToBox(p, a.rect);
      const rows: HTMLElement[] = [row(t('pdf.kind'), el('span', { textContent: annotationName(a) }))];
      const geometry = (key: 'x' | 'y' | 'w' | 'h', label: string) => numberField({ value: Math.round(box[key] / MM), unit: 'mm', label, step: 1,
        onChange: (v) => {
          const next = { ...box, [key]: v * MM };
          attempt(async () => {
            if (key === 'w' || key === 'h') {
              if (!a.new) throw new Error(t('pdf.resizeExisting'));
              await runEdit({ op: 'resizeAnnotation', id: a.id, rect: boxToRect(p, next) });
            } else {
              const [x0, y0] = toPdf(p, box.x, box.y), [x1, y1] = toPdf(p, next.x, next.y);
              await runEdit({ op: 'moveAnnotation', id: a.id, dx: x1 - x0, dy: y1 - y0 });
            }
          });
        } });
      rows.push(row(t('pdf.position'), el('div', { className: 'kit-pair' }, geometry('x', 'X'), geometry('y', 'Y'))));
      if (a.new) rows.push(row(t('pdf.size'), el('div', { className: 'kit-pair' }, geometry('w', 'W'), geometry('h', 'H'))));
      if (a.new && a.style && !a.image && a.subtype !== 'FreeText') {
        const st = a.style;
        rows.push(row(t('kit.colour'), colorWell({ label: t('kit.colour'), value: hex(st.stroke),
          onChange: (v) => v && attempt(() => runEdit({ op: 'styleAnnotation', id: a.id, style: { ...st, stroke: unhex(v) } })) })));
        if (a.subtype === 'Square' || a.subtype === 'Circle') rows.push(row(t('pdf.fill'), colorWell({ label: t('pdf.fill'), value: st.fill ? hex(st.fill) : null, allowNone: true,
          onChange: (v) => attempt(() => runEdit({ op: 'styleAnnotation', id: a.id, style: { ...st, fill: v ? unhex(v) : null } })) })));
        if (a.subtype !== 'Highlight') rows.push(row(t('pdf.lineWidth'), numberField({ value: st.width, min: 0, max: 24, step: 0.5, unit: 'pt',
          onChange: (v) => attempt(() => runEdit({ op: 'styleAnnotation', id: a.id, style: { ...st, width: v } })) })));
      }
      if (a.subtype === 'Text' || a.subtype === 'FreeText') {
        const area = el('textarea', { className: 'kit-textarea', value: a.contents, rows: 4, dir: 'auto', aria: { label: t('pdf.noteText') } });
        area.addEventListener('change', () => { if (area.value.trim() && area.value !== a.contents) attempt(() => runEdit({ op: 'noteText', id: a.id, text: area.value })); });
        rows.push(row(t('pdf.noteText'), area, { wide: true }));
      }
      const remove = el('button', { type: 'button', className: 'outline-button danger', disabled: !editable() }, icon('close'), el('span', { textContent: t('pdf.deleteAnnotation') }));
      remove.addEventListener('click', () => busy(remove, () => deleteAnnotations(selected!.page, [a.id])));
      rows.push(el('div', { className: 'kit-actions' }, remove));
      parts.push(section(t('pdf.annotation'), rows));
    } else if (selection) {
      const copy = el('button', { type: 'button', className: 'outline-button' }, icon('copy'), el('span', { textContent: t('edit.copy') }));
      copy.addEventListener('click', () => busy(copy, copyText));
      const marks = (['highlight', 'underline', 'strikeout'] as Tool[]).map((k) => {
        const b = el('button', { type: 'button', className: 'outline-button', disabled: !editable() }, el('span', { textContent: t(`pdf.tool.${k}`) }));
        b.addEventListener('click', () => busy(b, () => markSelection(k)));
        return b;
      });
      parts.push(section(t('pdf.selectedText'), [el('div', { className: 'kit-actions wrap' }, copy, ...marks)]));
    }
    // Document
    const meta = (['Title', 'Author', 'Subject', 'Keywords'] as const).map((key) => {
      const input = el('input', { className: 'kit-text', value: state.metadata[key] ?? '', dir: 'auto', readOnly: !editable(), aria: { label: t(`pdf.meta.${key}`) } });
      input.addEventListener('change', () => attempt(() => runEdit({ op: 'metadata', values: { [key]: input.value } })));
      return row(t(`pdf.meta.${key}`), input);
    });
    parts.push(section(t('pdf.document'), [
      row(t('pdf.pages'), el('span', { textContent: number(state.pages.length) })),
      row(t('pdf.fileSize'), el('span', { textContent: bytesText(snapshot.length) })),
      ...meta,
      ...(state.signed ? [el('p', { className: 'muted small', textContent: t('pdf.signedReadOnly') })] : []),
    ], { collapsed: !!a }));
    // Bookmarks
    const marksList = el('ul', { className: 'pdf-bookmarks' }, ...state.bookmarks.map((line, i) => {
      const depth = Math.floor((line.length - line.trimStart().length) / 2);
      const go = el('button', { type: 'button', className: 'link-button', textContent: line.trim(), dir: 'auto' });
      go.style.paddingInlineStart = `${depth * 12}px`;
      go.addEventListener('click', () => attempt(async () => { const page = await run({ op: 'bookmarkGo', index: i }) as number; goTo(page); }));
      const rename = el('button', { type: 'button', className: 'icon-button small', title: t('menu.rename'), aria: { label: t('menu.rename') }, disabled: !editable() }, icon('rename'));
      rename.addEventListener('click', () => attempt(async () => {
        const v = await formDialog(t('menu.rename'), [{ key: 'title', label: t('pdf.bookmarkTitle'), value: line.trim() }], t('common.done'));
        if (v?.title.trim()) await runEdit({ op: 'bookmarkRename', index: i, title: v.title.trim() });
      }));
      const del = el('button', { type: 'button', className: 'icon-button small', title: t('pdf.delete'), aria: { label: t('pdf.delete') }, disabled: !editable() }, icon('close'));
      del.addEventListener('click', () => attempt(() => runEdit({ op: 'bookmarkDelete', index: i })));
      return el('li', {}, go, rename, del);
    }));
    const addMark = el('button', { type: 'button', className: 'icon-button small', title: t('pdf.addBookmark'), aria: { label: t('pdf.addBookmark') }, disabled: !editable() }, icon('plus'));
    addMark.addEventListener('click', () => attempt(addBookmark));
    parts.push(section(t('pdf.bookmarks'), [state.bookmarks.length ? marksList : el('p', { className: 'muted small', textContent: t('pdf.noBookmarks') })],
      { collapsed: !state.bookmarks.length, actions: [addMark] }));
    // Attachments
    const files = el('ul', { className: 'pdf-attachments' }, ...state.attachments.map((name) => {
      const save = el('button', { type: 'button', className: 'link-button', textContent: name, dir: 'auto', title: t('editor.download') });
      save.addEventListener('click', () => attempt(async () => download(await call<Uint8Array>('pdfAttachment', handle, name), name, 'application/octet-stream')));
      const del = el('button', { type: 'button', className: 'icon-button small', title: t('pdf.delete'), aria: { label: t('pdf.delete') }, disabled: !editable() }, icon('close'));
      del.addEventListener('click', () => attempt(() => runEdit({ op: 'attachmentDelete', name })));
      return el('li', {}, icon('attach'), save, del);
    }));
    const addFile = el('button', { type: 'button', className: 'icon-button small', title: t('pdf.addAttachment'), aria: { label: t('pdf.addAttachment') }, disabled: !editable() }, icon('plus'));
    addFile.addEventListener('click', () => attempt(addAttachment));
    parts.push(section(t('pdf.attachments'), [state.attachments.length ? files : el('p', { className: 'muted small', textContent: '—' })],
      { collapsed: !state.attachments.length, actions: [addFile] }));
    if (state.formFields.length) {
      parts.push(section(t('pdf.formFields'), [el('table', { className: 'fields' },
        el('tbody', {}, ...state.formFields.map((f) => el('tr', {}, el('td', { textContent: f.name, dir: 'auto' }), el('td', { textContent: f.value, dir: 'auto' })))))],
      { collapsed: true }));
    }
    const decorations = Object.entries(state.decorations).filter(([, on]) => on);
    if (decorations.length) {
      const remove = el('button', { type: 'button', className: 'outline-button', disabled: !editable() }, el('span', { textContent: t('pdf.removeDecorations') }));
      remove.addEventListener('click', () => busy(remove, removeDecorations));
      parts.push(section(t('pdf.decorations'), [el('p', { className: 'muted small', textContent: decorations.map(([k]) => t(`pdf.${k}`)).join(', ') }), el('div', { className: 'kit-actions' }, remove)]));
    }
    inspector.replaceChildren(...parts);
  };

  // MARK: Keyboard
  const keydown = (e: KeyboardEvent) => {
    if (e.key === 'Escape') { setTool('select'); clearSelection(); renderInspector(); return; }
    if ((e.target as HTMLElement).closest('.kit-layer') && selected) return;
    if (e.key === 'PageDown' || (e.key === 'ArrowRight' && !selected)) { e.preventDefault(); goTo(current + 1); }
    else if (e.key === 'PageUp' || (e.key === 'ArrowLeft' && !selected)) { e.preventDefault(); goTo(current - 1); }
    else if (e.key === 'Home') { e.preventDefault(); goTo(0); }
    else if (e.key === 'End') { e.preventDefault(); goTo(state.pages.length - 1); }
    else if (e.key === '+' || e.key === '=') zoomStep(1);
    else if (e.key === '-') zoomStep(-1);
  };

  // MARK: Menus
  const toolItems = (ids: [Tool, string][]): MenuItem[] => ids.map(([id, ic]) => ({ label: t(`pdf.tool.${id}`), icon: ic, radio: true, checked: activeTool === id,
    disabled: id !== 'select' && !editable(), run: () => setTool(id) }));
  const editing = !state.signed && state.editable;
  buildPages();
  updatePosition();
  setTool('select');
  renderInspector();
  const badge = state.signed ? { text: t('pdf.signedBadge'), title: t('pdf.signedReadOnly') }
    : !state.editable ? { text: t('pdf.readOnlyBadge'), title: t('pdf.readOnly') } : undefined;

  const assistantPage = (v: string | undefined) => pageNumber(v, state.pages.length);
  return {
    body: stage,
    sidebar: rail,
    inspector,
    badge,
    keydown,
    assistantState: () => ({ page: current + 1, pages: state.pages.length, editable: state.editable, signed: state.signed, tool: activeTool,
      metadata: Object.fromEntries(Object.entries(state.metadata).map(([k, v]) => [k, v.slice(0, 500)])), bookmarks: state.bookmarks.slice(0, 20),
      attachments: state.attachments, formFields: state.formFields.slice(0, 50), decorations: state.decorations, canUndo: state.canUndo || past.length > 0,
      selectedAnnotation: selectedAnnot() ? { id: selected!.id, kind: selectedAnnot()!.subtype, page: selected!.page + 1 } : null,
      annotationsOnPage: (annots.get(current) ?? []).map((a) => ({ id: a.id, kind: a.subtype, text: a.contents.slice(0, 200) })) }),
    assistantActions: () => [
      { id: 'go_to_page', label: t('pdf.goTo'), value: 'Page number, starting at 1', run: (v) => goTo(assistantPage(v)) },
      { id: 'read_pdf_panel', readOnly: true, label: t('pdf.document'), value: 'document, bookmarks, attachments, or fields',
        run: (v) => { if (v === 'document') return state.metadata; if (v === 'bookmarks') return state.bookmarks;
          if (v === 'attachments') return state.attachments; if (v === 'fields') return state.formFields; throw new Error('Unknown PDF panel.'); } },
      { id: 'read_page_text', readOnly: true, label: t('pdf.pageText'), value: 'Page number, starting at 1',
        run: async (v) => (await pageText(assistantPage(v))).chars.replace(/\r\n|\r/g, '\n').slice(0, 20000) },
      { id: 'search_text', label: t('pdf.search'), value: 'Text to find', run: async (v) => { searchInput.value = v ?? ''; await search(v ?? ''); return { matches: hits.length }; } },
      { id: 'insert_signature', label: t('pdf.sign'), value: 'Name to sign with (a handwritten signature is generated and placed on the current page)',
        run: async (v) => {
          if (!v?.trim()) throw new Error('Give a name.');
          const options = await json<{ forms: { value: number }[]; pens: { value: number }[] }>('signatureOptions');
          const [design] = await json<string[]>('signatureDesigns', 1, Number(options.forms[0]?.value ?? 0), String(Date.now()));
          return { id: await placeMark(await renderMark({ kind: 'signature', name: v.trim(), design, pen: Number(options.pens[0]?.value ?? 1), ink: 'blue' }, v.trim())) };
        } },
      { id: 'insert_stamp', label: t('pdf.stamp'), value: 'Stamp template id (e.g. office.approved)',
        run: async (v) => {
          // The template's fields filled as the dialog fills them: today's date in date fields, the example elsewhere.
          const id = v?.trim() || 'office.approved';
          const template = (await json<StampTemplate[]>('stampTemplates', language)).find((x) => x.id === id);
          if (!template) throw new Error('Unknown stamp template ' + id);
          const values = Object.fromEntries(template.fields.map((f) => [f.key, f.date ? today() : f.example]));
          return { id: await placeMark(await renderMark({ kind: 'stamp', template: id, values, ink: '' }, template.title)) };
        } },
      { id: 'add_annotation', label: t('pdf.annotate'),
        value: 'JSON {kind: rectangle|ellipse|line|whiteout|textbox|note|highlight-area, page (1-based), x, y, w, h in mm from the top-left, text?}',
        run: async (v) => {
          const a = JSON.parse(v ?? '{}');
          const page = assistantPage(String(a.page ?? current + 1));
          const p = pageInfo(page);
          const b = { x: Number(a.x) * MM, y: Number(a.y) * MM, w: Number(a.w ?? 40) * MM, h: Number(a.h ?? 20) * MM };
          const kind = a.kind === 'textbox' ? 'freetext' : a.kind === 'whiteout' ? 'rectangle' : a.kind;
          return runEdit({ op: 'annotate', page, kind, rect: boxToRect(p, b), text: a.text ?? '', style: kind === 'note' || kind === 'freetext' ? null : styleFor(a.kind) });
        } },
      { id: 'mark_text', label: t('pdf.tool.highlight'), value: 'JSON {text, kind: highlight|underline|strikeout, occurrence?: 1-based}',
        run: async (v) => {
          const a = JSON.parse(v ?? '{}');
          await search(String(a.text ?? ''));
          const h = hits[(Number(a.occurrence) || 1) - 1];
          if (!h) throw new Error('Text not found.');
          selection = { page: h.page, start: h.start, end: h.end };
          await markSelection(a.kind ?? 'highlight');
        } },
      { id: 'delete_annotation', label: t('pdf.deleteAnnotation'), value: 'Annotation id from annotationsOnPage', run: (v) => deleteAnnotations(current, [v ?? '']) },
      { id: 'set_form_field', label: t('pdf.formFields'), value: 'name=value', run: (v) => {
        const at = (v ?? '').indexOf('=');
        if (at < 1) throw new Error('Use name=value.');
        return runEdit({ op: 'formValue', name: v!.slice(0, at), value: v!.slice(at + 1) });
      } },
      { id: 'rotate_page', label: t('pdf.rotateRight'), value: 'Page number, starting at 1', run: (v) => rotate(90, assistantPage(v)) },
      { id: 'delete_page', label: t('pdf.deletePage'), value: 'Page number, starting at 1', run: (v) => deletePage(assistantPage(v)) },
      { id: 'insert_blank_page', label: t('pdf.insertBlank'), value: 'Insert after this page number', run: (v) => insertBlank(assistantPage(v)) },
      { id: 'move_page', label: t('pdf.movePage'), value: 'from,to (page numbers)', run: (v) => {
        const [from, to] = (v ?? '').split(',').map((x) => assistantPage(x.trim()));
        return movePage(from, to);
      } },
      { id: 'extract_pages', label: t('pdf.extract'), value: 'Page range such as 1-3,5', run: (v) => extract(parsePages(v ?? '', state.pages.length)) },
      { id: 'add_watermark', label: t('pdf.watermark'), value: 'Watermark text', run: (v) => runEdit({ op: 'watermark', text: v || t('pdf.watermarkDefault') }) },
      { id: 'add_page_numbers', label: t('pdf.pageNumbers'), value: 'plain, pageOfTotal or dashes', run: (v) => runEdit({ op: 'pageNumbers', format: v || 'plain' }) },
      { id: 'add_bookmark', label: t('pdf.addBookmark'), value: 'Title (for the current page)', run: (v) => runEdit({ op: 'bookmarkAdd', page: current, title: v ?? '' }) },
      { id: 'set_metadata', label: t('pdf.document'), value: 'Key=value (Title, Author, Subject, Keywords)', run: (v) => {
        const at = (v ?? '').indexOf('=');
        if (at < 1) throw new Error('Use Key=value.');
        return runEdit({ op: 'metadata', values: { [v!.slice(0, at)]: v!.slice(at + 1) } });
      } },
    ],
    toolbar: [
      zoomButton, 'sep',
      previous, el('span', { className: 'pdf-goto-group' }, position, pageTotal), nextPage, 'sep',
      toolButton('select', 'pointer'), ...(editing ? [toolButton('edittext', 'text')] : []), 'sep',
      toolButton('highlight', 'highlighter'), toolButton('underline', 'underline'), toolButton('strikeout', 'strike'), markControl, 'sep',
      ...(editing ? [toolButton('pen', 'pen'), toolButton('line', 'line'), toolButton('arrow', 'arrow'), toolButton('rectangle', 'frame'), toolButton('ellipse', 'ellipse'), colourControl, widthControl, 'sep' as const,
        toolButton('textbox', 'textBox'), toolButton('note', 'chat'), toolButton('whiteout', 'whiteout'), 'sep' as const, signButton, 'sep' as const] : []),
      searchInput, searchCount, tool('prev', t('pdf.previousMatch'), () => stepHit(-1)), tool('next', t('pdf.nextMatch'), () => stepHit(1)), 'sep',
      undoButton, redoButton,
    ],
    dispose: () => {
      closed = true;
      observer.disconnect();
      document.removeEventListener('copy', onCopy);
      renderer.dispose();
      for (const h of [handle, ...past, ...future]) call('pdfClose', h).catch(() => {});
    },
    // Saving waits for edits still on their way to the engine (a form value committed by the same click).
    download: () => serial(async () => {
      const bytes = await call<Uint8Array>('pdfSave', handle, true);
      if (!(await ctx.save(bytes, 'pdf'))) return;
      savedHandle = handle;
      state.dirty = false;
      ctx.changed();
    }),
    dirty: () => state.dirty || handle !== savedHandle,
    edited: () => everEdited,
    undo, redo,
    exports: [],
    extraExports: [
      { label: t('pdf.extractThis'), run: () => extract([current]) },
      { label: t('pdf.extract') + '…', run: () => extract() },
      { label: t('pdf.protect') + '…', run: protect },
    ],
    fileItems: [
      { label: t('pdf.combine') + '…', icon: 'file', run: combine },
      ...(editing ? [{ label: t('pdf.signCertificate') + '…', icon: 'lock', run: certificateSign }] : []),
    ],
    menus: [
      { label: t('menu.edit'), items: () => [
        { label: t('edit.undo'), icon: 'undo', shortcut: shortcut('Z'), disabled: !state.canUndo && !past.length, run: undo },
        { label: t('edit.redo'), icon: 'redo', disabled: !state.canRedo && !future.length, run: redo },
        SEP,
        { label: t('edit.copy'), icon: 'copy', disabled: !selection, run: copyText },
        { label: t('pdf.deleteAnnotation'), icon: 'close', disabled: !selectedAnnot() || !editable(), run: () => deleteAnnotations(selected!.page, [selected!.id]) },
        SEP,
        ...toolItems([['select', 'pointer'], ...(editing ? [['edittext', 'text'] as [Tool, string]] : [])]),
        SEP,
        { label: t('pdf.search'), icon: 'search', shortcut: shortcut('F'), run: () => searchInput.focus() },
      ] },
      { label: t('menu.view'), items: () => [...zoomItems(), SEP,
        { label: t('pdf.firstPage'), icon: 'first', run: () => goTo(0) }, { label: t('pdf.lastPageItem'), icon: 'last', run: () => goTo(state.pages.length - 1) },
        SEP, ...fullScreenItem()] },
      ...(editing ? [{ label: t('pdf.annotate'), items: (): MenuItem[] => [
        ...toolItems([['highlight', 'highlighter'], ['underline', 'underline'], ['strikeout', 'strike']]), SEP,
        ...toolItems([['pen', 'pen'], ['line', 'line'], ['arrow', 'arrow'], ['rectangle', 'frame'], ['ellipse', 'ellipse']]), SEP,
        ...toolItems([['textbox', 'textBox'], ['note', 'chat'], ['whiteout', 'whiteout'], ['redact', 'redact']]),
      ] }, { label: t('pdf.insert'), items: (): MenuItem[] => [
        { label: t('pdf.sign') + '…', icon: 'sign', actionId: 'pdf_sign', run: () => sign('signature') },
        { label: t('pdf.stamp') + '…', icon: 'stamp', run: () => sign('stamp') },
        { label: t('marks.library') + '…', icon: 'bookmark', run: () => sign('library') },
        SEP,
        { label: t('pdf.insertBlank'), icon: 'newFile', run: () => insertBlank() },
        { label: t('pdf.insertPdf') + '…', icon: 'file', run: () => insertPdf() },
        SEP,
        { label: t('pdf.addBookmark') + '…', icon: 'bookmark', run: addBookmark },
        { label: t('pdf.addAttachment') + '…', icon: 'attach', run: addAttachment },
      ] }, { label: t('pdf.pagesMenu'), items: (): MenuItem[] => [
        ...pageMenu(current), SEP,
        { label: t('pdf.moveUp'), icon: 'up', disabled: current === 0, run: () => movePage(current, current - 1) },
        { label: t('pdf.moveDown'), icon: 'down', disabled: current + 1 >= state.pages.length, run: () => movePage(current, current + 1) },
        SEP,
        { label: t('pdf.pageLabels') + '…', run: pageLabels },
      ] }, { label: t('pdf.tools'), items: (): MenuItem[] => [
        { label: t('pdf.watermark') + '…', run: () => decorate('watermark') },
        { label: t('pdf.headerFooter') + '…', run: () => decorate('headerFooter') },
        { label: t('pdf.pageNumbers') + '…', run: () => decorate('pageNumbers') },
        { label: t('pdf.removeDecorations'), disabled: !Object.values(state.decorations).some(Boolean), run: removeDecorations },
        SEP,
        { label: t('pdf.tool.redact'), icon: 'redact', run: () => setTool('redact') },
        { label: t('pdf.compress'), icon: 'compress', run: compress },
        SEP,
        { label: t('pdf.combine') + '…', icon: 'file', run: combine },
        { label: t('pdf.protect') + '…', icon: 'lock', run: protect },
        { label: t('pdf.signCertificate') + '…', icon: 'lock', run: certificateSign },
      ] }] : [{ label: t('pdf.tools'), items: (): MenuItem[] => [
        { label: t('pdf.combine') + '…', icon: 'file', run: combine },
        { label: t('pdf.extract') + '…', run: () => extract() },
      ] }]),
    ],
  };
}
