// Documents: the editable A4 page over the edit42 document session.
import { el } from '../dom';
import { call, json } from '../engine';
import { FONT_CATEGORIES, type FontPreview, type FontUse, type LibraryFont, type PrintFontNeeds, cssFontFamily, ensureLibraryFonts, ensurePrintFonts,
  fontLibrary, fontPreviews } from '../fonts';
import { LANGUAGES, language, t } from '../i18n';
import { icon } from '../icons';
import { type Context, EditSession, type Editor, type SaveAs, type SaveFormat, editorAssistant, fullScreenItem, historyControls, isMod, toggleTool, zoomControl } from '../shell/app';
import { chooseMark } from '../shared/marks';
import { docRulers } from './doc-ruler';
import { colorButton, colorWell, numberField, pair, reveal, row, section, segmented } from '../shell/kit';
import { type MenuItem, SEP, ask, attempt, dropdown, notify, openMenus, showMenu, showStats, tool, showAttached } from '../shell/ui';
import { MAC, bytesText, message, number, shortcut } from '../shell/util';
import { type DocView, rememberedView, statusBar, viewSwitch } from './doc-views';
import { viewMarkup, viewTextFile } from './text-documents';
import { textKindOf } from './text-model';

// MARK: - Documents

export function documentKind(kind: string): string {
  return kind === 'markdown' ? 'md' : kind === 'htm' ? 'html' : kind;
}

// The page around the document's own HTML (view-only documents): A4 paper with margins. Links cannot navigate
// (the frame is sandboxed without popups or top navigation) and the frame runs no scripts.
export const PAPER_STYLE = `<base target="_blank"><style>
html{background:#fff;color:#1f1f1f;color-scheme:light}
body{margin:0;padding:84px 96px 96px;font:16px/1.55 "Helvetica Neue",Arial,"Noto Sans",sans-serif;overflow:hidden;word-wrap:break-word}
img{max-width:100%;height:auto}table{border-collapse:collapse;max-width:100%}td,th{vertical-align:top}
a{color:#2457c5;pointer-events:none}
@media (max-width:600px){body{padding:28px 22px 40px}}
</style>`;

/** The formats DOC42 writes on the web. PDF is written as a copy: DOC42 cannot edit it. Word 97 (.doc) files open
 *  but are not written: they are saved as .docx. */
export const DOC_FORMATS: [string, () => string][] = [
  ['docx', () => 'Microsoft Word'], ['odt', () => t('format.odt')], ['rtf', () => t('format.rtf')], ['epub', () => 'EPUB'],
  ['md', () => 'Markdown'], ['html', () => t('format.html')], ['txt', () => t('format.txt')], ['pdf', () => 'PDF'],
];

/** How much formatting a format holds: plain text < Markdown < HTML and EPUB < Word, OpenDocument and RTF. */
const richness = (kind: string) => ['docx', 'doc', 'odt', 'rtf'].includes(kind) ? 3 : kind === 'html' || kind === 'epub' ? 2 : kind === 'md' ? 1 : 0;
/** The loss line Save As shows for `to` when a `from` file has formatting it cannot hold. */
function lossLine(from: string, to: string): string | undefined {
  const rich = richness(from);
  if (to === 'md' && rich > 1) return t('doc.lossMarkdown');
  if (to === 'txt' && rich > 0) return t('doc.lossText');
  if (to === 'html' && rich > 2) return t('doc.lossHtml');
  return undefined;
}

/** Save As formats for a file of `from` (docx, doc, odt, rtf, epub, md, html or txt); PDF is a copy (the shell names
 *  the file). */
export const saveFormats = (from: string): SaveFormat[] =>
  DOC_FORMATS.map(([ext, label]) => ({ ext, label: label(), loss: lossLine(from, ext), copy: ext === 'pdf' || undefined }));

/** Save As for a document of `kind`: a Word 97 file is saved as Word (.docx), with the line saying so. */
export const documentSaveAs = (kind: string, write: SaveAs['write']): SaveAs => kind === 'doc'
  ? { current: 'docx', formats: saveFormats(kind), write, note: t('doc.word97SavedAsDocx') }
  : { current: kind, formats: saveFormats(kind), write };

/** Local date and time for the PDF's DATE/TIME fields (the engine cannot read the clock). */
function pdfOptions(title: string): string {
  const now = new Date();
  const pad = (n: number) => String(n).padStart(2, '0');
  return JSON.stringify({ title, fileName: title, date: `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`,
    time: `${pad(now.getHours())}:${pad(now.getMinutes())}`, utcOffset: -now.getTimezoneOffset() });
}

/**
 * A PDF made by the engine (`make`, given the options JSON) after it has the fonts the document needs (`needs`, the
 * JSON of `documentFontNeeds`/`editFontNeeds`): missing ones are fetched from the app's own font folders, with a notice
 * while they download. Text whose font cannot be had prints in a fallback font, and a warning names it.
 */
export async function printPdf(needs: () => Promise<string>, make: (options: string) => Promise<Uint8Array>, title: string): Promise<Uint8Array> {
  const list = (names: string[]) => new Intl.ListFormat(language, { type: 'conjunction' }).format(names);
  const report = await ensurePrintFonts(JSON.parse(await needs()) as PrintFontNeeds, language,
    (names) => notify(t('doc.fontsDownloading', { scripts: list(names) })));
  const pdf = await make(pdfOptions(title));
  // After the shell's "saved" message, which would otherwise replace the warning.
  if (report.fallback.length) setTimeout(() => notify(t('doc.fontsFallback', { scripts: list(report.fallback) }), 'warn'), 0);
  return pdf;
}

/** The document as printable content: its HTML in a shadow root (scripts and handlers removed). */
export function printableDocument(html: string): Node {
  const parsed = new DOMParser().parseFromString(html, 'text/html');
  parsed.querySelectorAll('script, iframe, object, embed, base, link, meta').forEach((n) => n.remove());
  parsed.querySelectorAll('*').forEach((n) => [...n.attributes].forEach((a) => /^on/i.test(a.name) && n.removeAttribute(a.name)));
  const host = el('div', { className: 'print-document' });
  const shadow = host.attachShadow({ mode: 'open' });
  const styles = [...parsed.querySelectorAll('style')].map((s) => s.outerHTML.replace(/\b(html|body)\b/g, '.doc')).join('');
  shadow.innerHTML = `<style>.doc{font:12pt/1.5 "Helvetica Neue",Arial,"Noto Sans",sans-serif;color:#000}img{max-width:100%;height:auto}table{border-collapse:collapse}a{color:inherit}</style>${styles}<div class="doc">${parsed.body.innerHTML}</div>`;
  return host;
}

export type Pos = { id: number; offset: number };
export type DocRun = { text: string; bold?: boolean; italic?: boolean; underline?: boolean; strike?: boolean; size?: number; font?: string;
  color?: string; highlight?: string; link?: string; revision?: number; inserted?: boolean; deleted?: boolean };
export type DocParagraph = { type: 'paragraph'; id: number; style: string; level: number | null; align: string; indent: number;
  leftIndent?: number; firstLineIndent?: number; rightIndent?: number; tabs?: { pos: number; align: string }[];
  list: { id: number; numbered: boolean; level: number } | null; runs: DocRun[] };
export type DocBlock = DocParagraph
  | { type: 'table'; id: number; rows: { paragraphs: DocParagraph[]; rowSpan: number; colSpan: number; fill: string | null }[][] }
  | { type: 'image'; id: number; mime: string; alt: string; width: number; height: number }
  | { type: 'break' };
export type DocStats = { words: number; characters: number; charactersWithoutSpaces: number; paragraphs: number };
/** Page size and margins of the document (its first section), millimetres. */
export type DocPage = { widthMm: number; heightMm: number; marginTopMm: number; marginRightMm: number; marginBottomMm: number; marginLeftMm: number };
export type DocRevision = { id: number; insertion: boolean; author: string; date: string | null; start: Pos; end: Pos; text: string };
export type DocSnapshot = { editable: boolean; reason: string | null; blocks: DocBlock[]; selection: { anchor: Pos; focus: Pos } | null;
  stats: DocStats; canUndo: boolean; canRedo: boolean; dirty: boolean; page: DocPage; trackChanges: boolean; revisions: DocRevision[] };
/** Text formatting for typing at the caret or a selection; colours are #rrggbb or "none". */
export type Marks = { bold?: boolean; italic?: boolean; underline?: boolean; strike?: boolean; font?: string; size?: number;
  color?: string; highlight?: string };

export const STYLE_NAMES = ['normal', 'heading1', 'heading2', 'heading3'] as const;
export const styleLabel = (style: string) => (style.startsWith('heading') ? t('format.heading', { level: style.slice(7) }) : t('format.normal'));
/** Library fonts standing in for document fonts this computer lacks (Calibri → Carlito), by family name; filled
 *  as documents load (`loadDocumentFonts`). */
export const fontSubstitutes = new Map<string, LibraryFont>();
export const cssFont = (font: string) => cssFontFamily(font, fontSubstitutes.get(font) ?? null);

/** Whether the computer has a font of this family (text measured in it differs from every generic fallback). */
export const localFonts = new Map<string, boolean>();
export function installedLocally(family: string): boolean {
  let known = localFonts.get(family);
  if (known === undefined) {
    const context = document.createElement('canvas').getContext('2d');
    const sample = 'mmmmmmmmmmlliiWWЖжю 0123';
    const quoted = `"${family.replace(/["\\]/g, '')}"`;
    known = !!context && ['monospace', 'serif', 'sans-serif'].some((generic) => {
      context.font = `40px ${generic}`;
      const base = context.measureText(sample).width;
      context.font = `40px ${quoted}, ${generic}`;
      return context.measureText(sample).width !== base;
    });
    localFonts.set(family, known);
  }
  return known;
}

/** Loads library substitutes for the fonts `uses` name that this computer lacks, then restyles text in them
 *  (`[data-font]` elements under `root`). Failures only leave the fallback font; they are reported in the console. */
export async function loadDocumentFonts(uses: FontUse[], root: ParentNode): Promise<void> {
  const missing = uses.filter((u) => u.font && !installedLocally(u.font));
  if (!missing.length) return;
  try {
    const resolved = await ensureLibraryFonts(missing);
    let changed = false;
    for (const [family, font] of resolved) {
      if (fontSubstitutes.get(family) !== font) {
        fontSubstitutes.set(family, font);
        changed = true;
      }
    }
    if (changed) root.querySelectorAll<HTMLElement>('[data-font]').forEach((n) => (n.style.fontFamily = cssFont(n.dataset.font!)));
  } catch (error) {
    console.warn('Document fonts:', error);
  }
}

/** An outline preview of a font's name, sized to the menu's text. */
export function fontPreviewNode(preview: FontPreview, label: string): SVGSVGElement {
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  svg.setAttribute('viewBox', `0 -880 ${Math.ceil(preview.advance) + 20} 1180`);
  svg.setAttribute('height', '18');
  svg.setAttribute('width', String(Math.ceil(((preview.advance + 20) * 18) / 1180)));
  svg.setAttribute('aria-hidden', 'true');
  svg.classList.add('font-preview');
  const path = document.createElementNS('http://www.w3.org/2000/svg', 'path');
  path.setAttribute('d', preview.d);
  path.setAttribute('fill', 'currentColor');
  svg.append(path);
  svg.dataset.label = label;
  return svg;
}

/** One paragraph of the editing surface; `data-para` marks the elements that map to the engine's paragraphs. */
export function paragraphNode(p: DocParagraph, tag: string, editable: boolean): HTMLElement {
  const node = document.createElement(tag);
  node.dir = 'auto';
  if (editable) {
    node.dataset.para = '';
    node.dataset.id = String(p.id);
  }
  if (p.align !== 'left') node.style.textAlign = p.align;
  // Indents in points (a negative first line hangs). List items keep their own marker indent.
  if (tag !== 'li') {
    const left = p.leftIndent ?? p.indent;
    if (left > 0) node.style.marginInlineStart = `${left}pt`;
    if (p.rightIndent && p.rightIndent > 0) node.style.marginInlineEnd = `${p.rightIndent}pt`;
    if (p.firstLineIndent) node.style.textIndent = `${p.firstLineIndent}pt`;
  }
  // List paragraphs inside table cells draw their own marker.
  if (p.list && tag === 'p') node.classList.add(p.list.numbered ? 'doc-cell-numbered' : 'doc-cell-bullet');
  // Custom left tab stops: each tab character is its own inline-block whose width `layoutTabs` sets so the text after it
  // starts at the next stop (the text content is unchanged, so caret positions still map to the engine's offsets).
  const tabbed = !!p.tabs?.length && p.runs.some((r) => r.text.includes('\t'));
  if (tabbed) {
    node.dataset.tabs = JSON.stringify(p.tabs!.map((tab) => tab.pos));
    node.dataset.left = String(tag === 'li' ? 0 : (p.leftIndent ?? p.indent));
  }
  for (const run of p.runs) {
    const span = document.createElement(run.link ? 'a' : 'span');
    if (tabbed && run.text.includes('\t')) {
      for (const part of run.text.split(/(\t)/)) {
        if (part === '\t') span.append(Object.assign(document.createElement('span'), { className: 'doc-tab', textContent: '\t' }));
        else if (part) span.append(part);
      }
    } else span.textContent = run.text;
    if (run.link) {
      // Links are shown, never followed: the page has no href to navigate to.
      span.className = 'doc-link';
      span.title = run.link;
    }
    const st = span.style;
    if (run.bold) st.fontWeight = '700';
    if (run.italic) st.fontStyle = 'italic';
    const lines = [run.underline || run.link ? 'underline' : '', run.strike ? 'line-through' : ''].filter(Boolean).join(' ');
    if (lines) st.textDecorationLine = lines;
    if (run.size) st.fontSize = `${run.size}pt`;
    if (run.font && run.font !== 'Arial') {
      st.fontFamily = cssFont(run.font);
      span.dataset.font = run.font;
    }
    if (run.color) st.color = run.color;
    if (run.highlight) st.backgroundColor = run.highlight;
    if (run.revision !== undefined) {
      // Tracked changes: insertions underlined, deletions struck through, in the review colour.
      span.classList.add(run.inserted ? 'doc-ins' : 'doc-del');
      span.dataset.revision = String(run.revision);
    }
    node.append(span);
  }
  if (!p.runs.some((r) => r.text)) node.append(document.createElement('br'));
  return node;
}

/**
 * Widths of the tab characters of paragraphs with custom tab stops (`paragraphNode`): measured left to right, each tab
 * reaches the next stop after it (positions in points from the text margin, i.e. the paragraph's left edge less its left
 * indent); past the last custom stop the defaults follow every 36 pt, as in Word.
 */
export function layoutTabs(root: ParentNode, zoom = 1) {
  for (const p of root.querySelectorAll<HTMLElement>('[data-tabs]')) {
    const stops = (JSON.parse(p.dataset.tabs ?? '[]') as number[]).sort((a, b) => a - b);
    const tabs = [...p.querySelectorAll<HTMLElement>('.doc-tab')];
    if (!tabs.length) continue;
    for (const tab of tabs) tab.style.width = '0px';
    const box = p.getBoundingClientRect();
    const rtl = getComputedStyle(p).direction === 'rtl';
    const leftPx = (Number(p.dataset.left) || 0) * 96 / 72;
    const origin = (rtl ? box.right : box.left) / zoom + (rtl ? leftPx : -leftPx);
    for (const tab of tabs) {
      const r = tab.getBoundingClientRect();
      const xPt = (rtl ? origin - r.right / zoom : r.left / zoom - origin) * 72 / 96;
      const next = stops.find((stop) => stop > xPt + 0.5) ?? (Math.floor(xPt / 36) + 1) * 36;
      tab.style.width = `${Math.max(1, (next - xPt) * 96 / 72)}px`;
    }
  }
}

/** The zoom (percent) at which the page fits the width of the canvas: a click on the status bar's percentage. */
function fitPageWidth(canvas: HTMLElement, wrap: HTMLElement, paper: HTMLElement) {
  const zoom = Number(wrap.style.zoom || 1);
  const width = paper.getBoundingClientRect().width / zoom;
  return width > 0 ? ((canvas.clientWidth - 48) / width) * 100 : 100;
}

/** The view of documents the engine cannot edit (tracked changes): the core's HTML on a sandboxed page. */
export async function previewDocument(ctx: Context, session: EditSession, reason: string): Promise<Editor> {
  const kind = documentKind(ctx.kind);
  const { file } = ctx;
  const [html, info] = await Promise.all([
    call<string>('documentHtml', file.bytes, kind),
    json<{ words: number; characters: number; paragraphs: number }>('documentInfo', file.bytes, kind),
  ]);
  const frame = el('iframe', { className: 'paper', title: t('doc.preview') });
  // Same origin (so the page can size the frame to its content) but no scripts, forms, popups or navigation.
  frame.setAttribute('sandbox', 'allow-same-origin');
  frame.srcdoc = /<head[^>]*>/i.test(html) ? html.replace(/<head[^>]*>/i, (m) => m + PAPER_STYLE) : PAPER_STYLE + html;
  const observer = new ResizeObserver(() => fit());
  const fit = () => {
    const doc = frame.contentDocument;
    if (doc?.documentElement) frame.style.height = `${Math.max(doc.documentElement.scrollHeight, 1123)}px`;
  };
  frame.addEventListener('load', () => {
    fit();
    observer.observe(frame);
  });
  const page = el('div', { className: 'page-wrap' }, frame);
  const canvas = el('div', { className: 'canvas doc-canvas' }, page);
  const zoom = zoomControl([50, 75, 90, 100, 125, 150, 200], 100, (z) => (page.style.zoom = String(z / 100)), false,
    () => fitPageWidth(canvas, page, frame));
  const views = pagedViews(canvas, kind);
  const write = (to: string) => convertSession(session, to, ctx.stem());
  const stats = () => showStats([
    [t('stats.words'), number(info.words)], [t('stats.characters'), number(info.characters)],
    [t('stats.paragraphs'), number(info.paragraphs)], [t('stats.format'), kind.toUpperCase()],
    [t('pdf.fileSize'), bytesText(file.bytes.length)],
  ]);
  return {
    body: el('div', { className: 'doc-view' }, canvas, statusBar([], [views.switcher.element, zoom.button])),
    assistantActions: () => [zoom.action()],
    assistantState: () => ({reason,words:info.words,paragraphs:info.paragraphs,view:views.current()}),
    toolbar: [tool('print', t('menu.print'), ctx.print), 'sep',
      tool('stats', t('stats.title'), stats, t('doc.words', { words: number(info.words) }))],
    exports: [],
    saveAs: documentSaveAs(kind, write),
    shortcut: (e) => views.switcher.key(e),
    fileItems: [{ label: t('stats.title'), icon: 'stats', run: stats }],
    menus: [{ label: t('menu.view'), items: () => [...views.switcher.items(), SEP, ...zoom.items(), SEP, ...fullScreenItem()] }],
    badge: { text: t('edit.viewOnly'), title: reason },
    printable: () => printableDocument(html),
    dispose: () => {
      observer.disconnect();
      session.close();
    },
  };
}

/** Pages and Continuous for Word, OpenDocument and RTF files (EPUB: Continuous only): Continuous drops the paper (the text follows the
 *  window's width, no page height); the last choice is remembered. */
function pagedViews(canvas: HTMLElement, kind: string, changed?: () => void) {
  // An EPUB book has no pages of its own: it is read and edited as one flowing text (Continuous only).
  const views: DocView[] = kind === 'epub' ? ['continuous'] : ['pages', 'continuous'];
  let view: DocView = kind === 'epub' ? 'continuous' : rememberedView('paged', views, 'pages');
  const show = (next: DocView) => {
    view = next;
    canvas.classList.toggle('continuous', next === 'continuous');
    switcher.set(next);
    changed?.();
  };
  const switcher = viewSwitch(views, view, kind === 'epub' ? null : 'paged', show);
  show(view);
  return { switcher, current: () => view };
}

/**
 * The session's document in another format; asks before leaving out Word package parts (null when declined). PDF is
 * the edited state laid out as printed, titled `title`; the session is not marked saved.
 */
async function convertSession(session: EditSession, to: string, title = ''): Promise<Uint8Array | null> {
  if (to === 'pdf') {
    return printPdf(() => call<string>('editFontNeeds', session.id), (options) => call<Uint8Array>('editPdfWith', session.id, options), title);
  }
  try {
    return await session.save(to, false);
  } catch (error) {
    const text = message(error);
    if (!/package parts/.test(text)) throw error;
    if (!(await ask(t('doc.convertAnyway', { error: text, format: to.toUpperCase() }), t('common.convertAnyway')))) return null;
    return session.save(to, true);
  }
}

type CellPlace = { table: number; row: number; col: number };
type DocTable = Extract<DocBlock, { type: 'table' }>;
type DocImage = Extract<DocBlock, { type: 'image' }>;
type Match = { id: number; offset: number; length: number };

/** Paper sizes offered in the inspector (portrait millimetres). */
export const PAPER_SIZES: [string, number, number][] = [
  ['A4', 210, 297], ['A5', 148, 210], ['A3', 297, 420], ['Letter', 215.9, 279.4], ['Legal', 215.9, 355.6],
];
const FONT_SIZES = [8, 9, 10, 10.5, 11, 12, 14, 16, 18, 20, 24, 28, 32, 36, 48, 60, 72];

/** Base64 of bytes, in chunks (pictures run to megabytes). */
function base64(bytes: Uint8Array): string {
  let text = '';
  for (let i = 0; i < bytes.length; i += 0x8000) text += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(text);
}

/** A picture as PNG or JPEG bytes: other formats (GIF, WebP, BMP…) are redrawn as PNG. */
async function pictureBytes(file: Blob): Promise<{ mime: string; bytes: Uint8Array }> {
  const bytes = new Uint8Array(await file.arrayBuffer());
  if (bytes[0] === 0x89 && bytes[1] === 0x50 && bytes[2] === 0x4e) return { mime: 'image/png', bytes };
  if (bytes[0] === 0xff && bytes[1] === 0xd8) return { mime: 'image/jpeg', bytes };
  const bitmap = await createImageBitmap(file);
  const canvas = Object.assign(document.createElement('canvas'), { width: bitmap.width, height: bitmap.height });
  canvas.getContext('2d')!.drawImage(bitmap, 0, 0);
  bitmap.close();
  const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, 'image/png'));
  if (!blob) throw new Error(t('doc.pictureUnreadable'));
  return { mime: 'image/png', bytes: new Uint8Array(await blob.arrayBuffer()) };
}

export async function viewDocument(ctx: Context): Promise<Editor> {
  // Markdown and HTML are edited as their own text, plain-text and source files in the text editor (text-documents.ts);
  // Download as ▸ another format converts a copy through the rich-document path.
  const route = ctx.file.blank ? 'rich' : textKindOf(ctx.file.name);
  if (route === 'markup') return viewMarkup(ctx);
  if (route === 'text') return viewTextFile(ctx);
  const kind = documentKind(ctx.kind);
  const { file } = ctx;
  const session = await EditSession.open(file, 'document', kind);
  let snap: DocSnapshot;
  try {
    snap = await session.snapshot<DocSnapshot>();
  } catch (error) {
    session.close();
    throw error;
  }
  // Documents the engine cannot draw for editing at all are shown as a sandboxed page. Tracked changes are not such a
  // case: they are drawn here, reviewed in the inspector, and the page becomes editable once the review is done.
  if (!snap.editable && !snap.revisions?.length && !snap.trackChanges) return previewDocument(ctx, session, snap.reason ?? '');

  // The editing surface: a contenteditable page whose every change goes to the engine as a command (beforeinput is
  // cancelled), then the page is redrawn from the session's snapshot.
  const surface = el('article', { className: 'doc-page', spellcheck: true, role: 'textbox',
    aria: { multiline: 'true', label: t('doc.editor') } });
  surface.contentEditable = 'true';
  const pageWrap = el('div', { className: 'page-wrap' }, surface);
  const noticeText = el('span', {});
  const notice = el('div', { className: 'doc-notice', role: 'status' }, icon('info', 'icon small'), noticeText);
  const canvas = el('div', { className: 'canvas doc-canvas' }, notice, pageWrap);
  // Rulers over and beside the page (Pages view): margins dragged there are page-setup commands like the inspector's.
  const rulers = docRulers({ canvas, pageWrap, setPage: (page) => setPage(page), editable: () => snap.editable,
    setIndent: (change) => {
      const sel = current();
      return send({ command: 'set_paragraph_indent', ids: selectedIds(), ...change }, { anchor: sel.anchor, focus: sel.focus });
    },
    setTabs: (stops) => {
      const sel = current();
      return send({ command: 'set_tab_stops', ids: selectedIds(), stops: stops.map((pos_pt) => ({ pos_pt, align: 'left' })) },
        { anchor: sel.anchor, focus: sel.focus });
    } });
  const images = new Map<number, Promise<string>>();
  function releaseImage(id: number, source: Promise<string>) {
    images.delete(id);
    void source.then(url => URL.revokeObjectURL(url), () => {});
  }
  let blocks = new Map<number, DocParagraph>();
  let order: number[] = [];
  let cells = new Map<number, CellPlace>();
  let tables = new Map<number, DocTable>();
  let pictures = new Map<number, DocImage>();
  let selectedPicture: number | null = null;
  /** The last selection in the page (engine positions), kept when focus moves to the toolbar or a menu. */
  let saved: { anchor: Pos; focus: Pos } | null = null;
  let pending: Marks = {};
  let composing: { anchor: Pos; focus: Pos } | null = null;
  let restoring = false;

  const imageNode = (image: DocImage) => {
    const img = el('img', { alt: image.alt, draggable: false });
    img.style.width = `${image.width}px`;
    let source = images.get(image.id);
    if (!source) {
      source = call<Uint8Array>('editImage', session.id, image.id)
        .then(bytes => URL.createObjectURL(new Blob([bytes as BlobPart], { type: image.mime })));
      images.set(image.id, source);
    }
    void source.then(url => { img.src = url; },
      () => img.replaceWith(el('span', { className: 'doc-missing', textContent: image.alt || t('slides.pictureLabel') })));
    const figure = el('figure', { className: `doc-image${selectedPicture === image.id ? ' selected' : ''}`, contentEditable: 'false',
      dataset: { id: String(image.id) }, title: image.alt }, img);
    // A click selects the picture (inspector: width, delete); the text caret stays where it was.
    figure.addEventListener('mousedown', (e) => {
      e.preventDefault();
      selectPicture(image.id);
    });
    return figure;
  };

  // Merged cells have covered slots in the model. Only their visible paragraphs participate in navigation.
  const visibleRows = (table: DocTable) => {
    const occupiedThrough: number[] = [];
    return table.rows.map((row, r) => row.flatMap((cell, col) => {
      if ((occupiedThrough[col] ?? 0) > r) return [];
      for (let i = col; i < Math.min(row.length, col + cell.colSpan); i++) occupiedThrough[i] = r + cell.rowSpan;
      return [{ cell, col }];
    }));
  };
  const tableNode = (table: DocTable, rows: ReturnType<typeof visibleRows>) =>
    el('table', { className: 'doc-table', dataset: { id: String(table.id) } }, el('tbody', {}, ...rows.map((row, r) =>
      el('tr', {}, ...row.map(({ cell, col }) => {
        const td = el('td', { rowSpan: cell.rowSpan, colSpan: cell.colSpan, dataset: { row: String(r), col: String(col) } },
          ...cell.paragraphs.map(p => paragraphNode(p, 'p', true)));
        if (cell.fill) td.style.backgroundColor = cell.fill;
        return td;
      })))));

  // Removing stale nodes first preserves every unaffected sibling, including the browser's selection.
  const reconcile = (parent: HTMLElement, children: HTMLElement[]) => {
    // Typing usually changes one block in place. A prefix/suffix scan skips the Set and DOM moves for that case.
    const existing = parent.childNodes;
    if (existing.length === children.length) {
      let first = 0;
      while (first < children.length && existing[first] === children[first]) first++;
      if (first === children.length) return;
      let last = children.length - 1;
      while (last > first && existing[last] === children[last]) last--;
      if (first === last) {
        parent.replaceChild(children[first], existing[first]);
        return;
      }
    }
    const keep = new Set<Node>(children);
    for (const child of [...parent.childNodes]) if (!keep.has(child)) child.remove();
    let cursor: ChildNode | null = parent.firstChild;
    for (const child of children) {
      if (child !== cursor) parent.insertBefore(child, cursor);
      cursor = child.nextSibling;
    }
  };
  let rendered = new Map<string, { contents: string; node: HTMLElement }>();
  let listNodes = new Map<string, HTMLElement>();
  let displayedEdited = session.edited, displayedDirty = session.status.dirty;
  const updateSaveState = () => {
    if (displayedEdited === session.edited && displayedDirty === session.status.dirty) return;
    displayedEdited = session.edited;
    displayedDirty = session.status.dirty;
    ctx.changed();
  };
  const draw = (next: DocSnapshot) => {
    snap = next;
    // Undo can release an id for the next picture. Its old bytes must not outlive that block.
    const present = new Set(next.blocks.flatMap(block => block.type === 'image' ? [block.id] : []));
    for (const [id, source] of images) if (!present.has(id)) releaseImage(id, source);
    if (selectedPicture !== null && !present.has(selectedPicture)) selectedPicture = null;
    blocks = new Map();
    order = [];
    cells = new Map();
    tables = new Map();
    pictures = new Map();
    const nextRendered: typeof rendered = new Map();
    const nextLists: typeof listNodes = new Map();
    const nodes: HTMLElement[] = [];
    let group: { list: HTMLElement; key: string; items: HTMLElement[] } | undefined;
    const finishGroup = () => {
      if (group) reconcile(group.list, group.items);
      group = undefined;
    };
    for (const [position, block] of next.blocks.entries()) {
      const key = block.type + ':' + ('id' in block ? block.id : position);
      const contents = JSON.stringify(block);
      const cached = rendered.get(key);
      let node = cached?.contents === contents ? cached.node : undefined;
      if (block.type === 'paragraph') {
        blocks.set(block.id, block);
        order.push(block.id);
        const tag = block.level !== null ? `h${Math.min(block.level + 1, 6)}` : block.list ? 'li' : 'p';
        if (!node) {
          node = paragraphNode(block, tag, true);
          if (tag === 'li' && block.list?.level) node.style.marginInlineStart = `${block.list.level * 24}px`;
        }
        if (block.list && tag === 'li') {
          const kind = block.list.id + ':' + block.list.numbered;
          if (group?.key !== kind) {
            finishGroup();
            const listKey = kind + ':' + block.id;
            const list = listNodes.get(listKey) ?? document.createElement(block.list.numbered ? 'ol' : 'ul');
            group = { list, key: kind, items: [] };
            nextLists.set(listKey, list);
            nodes.push(list);
          }
          group.items.push(node);
          nextRendered.set(key, { contents, node });
          continue;
        }
      } else if (block.type === 'table') {
        tables.set(block.id, block);
        const rows = visibleRows(block);
        rows.forEach((row, r) => row.forEach(({ cell, col }) => cell.paragraphs.forEach(p => {
          blocks.set(p.id, p);
          order.push(p.id);
          cells.set(p.id, { table: block.id, row: r, col });
        })));
        node ??= tableNode(block, rows);
      } else if (block.type === 'image') {
        pictures.set(block.id, block);
        node ??= imageNode(block);
      } else {
        node ??= el('hr', { className: 'doc-break', contentEditable: 'false' });
      }
      finishGroup();
      nextRendered.set(key, { contents, node });
      nodes.push(node);
    }
    finishGroup();
    rendered = nextRendered;
    listNodes = nextLists;
    reconcile(surface, nodes);
    surface.contentEditable = String(next.editable);
    surface.classList.toggle('review', !next.editable);
    notice.hidden = next.editable;
    noticeText.textContent = next.revisions.length ? t('doc.reviewFirst', { count: number(next.revisions.length) }) : t('doc.trackingOn');
    // The page: its paper size and margins (millimetres; phones keep their own narrow margins).
    const page = next.page;
    pageWrap.style.width = `${page.widthMm}mm`;
    surface.style.setProperty('--page-height', `${page.heightMm}mm`);
    surface.style.setProperty('--page-padding', `${page.marginTopMm}mm ${page.marginRightMm}mm ${page.marginBottomMm}mm ${page.marginLeftMm}mm`);
    rulers.update(page);
    const fontUses: FontUse[] = [];
    const collect = (p: DocParagraph) => p.runs.forEach((r) => r.font && r.font !== 'Arial' && fontUses.push(r));
    for (const block of next.blocks) {
      if (block.type === 'paragraph') collect(block);
      else if (block.type === 'table') block.rows.forEach((row) => row.forEach((cell) => cell.paragraphs.forEach(collect)));
    }
    const tabsNow = () => layoutTabs(surface, Number(pageWrap.style.zoom || 1));
    tabsNow();
    void loadDocumentFonts(fontUses, surface).then(tabsNow, () => undefined);
    words.textContent = t('doc.words', { words: number(next.stats.words) });
    history.update();
    showPage();
    showReview();
    contextKey = null;
    showContext();
    if (!findBar.hidden && findInput.value) void runFind(true);
    updateSaveState();
  };

  // Engine positions ↔ DOM positions. Offsets count Unicode characters (code points), as the engine does.
  const paragraphOf = (node: Node | null): HTMLElement | null => {
    const element = node instanceof Element ? node : node?.parentElement;
    const p = element?.closest<HTMLElement>('[data-para]');
    return p && surface.contains(p) ? p : null;
  };
  const paragraphs = () => [...surface.querySelectorAll<HTMLElement>('[data-para]')];
  const toPos = (node: Node, offset: number): Pos | null => {
    const p = paragraphOf(node);
    if (p) {
      const range = document.createRange();
      range.setStart(p, 0);
      try {
        range.setEnd(node, offset);
      } catch {
        return null;
      }
      return { id: Number(p.dataset.id), offset: [...range.toString()].length };
    }
    // A boundary between blocks (select all): the paragraph after it, or the end of the last one.
    if (node === surface || (node instanceof Element && surface.contains(node))) {
      const child = node.childNodes[offset] ?? null;
      const after = child ? (child instanceof Element ? (child.matches('[data-para]') ? child : child.querySelector('[data-para]')) : paragraphOf(child)) : null;
      if (after instanceof HTMLElement) return { id: Number(after.dataset.id), offset: 0 };
      const all = paragraphs();
      const before = child ? all.filter((p) => p.compareDocumentPosition(child) & Node.DOCUMENT_POSITION_FOLLOWING).at(-1) : all.at(-1);
      if (before) return { id: Number(before.dataset.id), offset: [...(before.textContent ?? '')].length };
    }
    return null;
  };
  const toDom = (pos: Pos): { node: Node; offset: number } | null => {
    const p = surface.querySelector<HTMLElement>(`[data-para][data-id="${pos.id}"]`);
    if (!p) return null;
    const walker = document.createTreeWalker(p, NodeFilter.SHOW_TEXT);
    let left = pos.offset;
    let last: Text | null = null;
    for (let node = walker.nextNode() as Text | null; node; node = walker.nextNode() as Text | null) {
      const chars = [...node.data];
      if (left <= chars.length) return { node, offset: chars.slice(0, left).join('').length };
      left -= chars.length;
      last = node;
    }
    return last ? { node: last, offset: last.data.length } : { node: p, offset: 0 };
  };
  const domRange = (from: Pos, to: Pos): Range | null => {
    const a = toDom(from);
    const b = toDom(to);
    if (!a || !b) return null;
    const range = document.createRange();
    range.setStart(a.node, a.offset);
    range.setEnd(b.node, b.offset);
    return range;
  };
  const index = (id: number) => order.indexOf(id);
  const before = (a: Pos, b: Pos) => index(a.id) < index(b.id) || (a.id === b.id && a.offset <= b.offset);
  const domSelection = (): { anchor: Pos; focus: Pos } | null => {
    const sel = document.getSelection();
    if (!sel?.anchorNode || !sel.focusNode || !surface.contains(sel.anchorNode)) return null;
    const anchor = toPos(sel.anchorNode, sel.anchorOffset);
    const focus = toPos(sel.focusNode, sel.focusOffset);
    return anchor && focus ? { anchor, focus } : null;
  };
  /** The current selection in document order, from the page or (when focus is elsewhere) the last one kept. */
  const current = () => {
    const sel = domSelection() ?? saved;
    if (!sel || !blocks.has(sel.anchor.id) || !blocks.has(sel.focus.id)) {
      const first = order[0];
      return { start: { id: first, offset: 0 }, end: { id: first, offset: 0 }, collapsed: true, anchor: { id: first, offset: 0 }, focus: { id: first, offset: 0 } };
    }
    const [start, end] = before(sel.anchor, sel.focus) ? [sel.anchor, sel.focus] : [sel.focus, sel.anchor];
    return { start, end, collapsed: start.id === end.id && start.offset === end.offset, ...sel };
  };
  const select = (sel: { anchor: Pos; focus: Pos }) => {
    saved = sel;
    const a = toDom(sel.anchor);
    const f = toDom(sel.focus);
    if (!a || !f) return;
    restoring = true;
    document.getSelection()?.setBaseAndExtent(a.node, a.offset, f.node, f.offset);
    restoring = false;
    updateTools();
  };
  const selectedIds = () => {
    const { start, end } = current();
    return order.slice(index(start.id), index(end.id) + 1);
  };
  const paragraphText = (id: number) => (blocks.get(id)?.runs ?? []).map((r) => r.text).join('');
  const runAt = (pos: Pos): DocRun | undefined => {
    const runs = blocks.get(pos.id)?.runs ?? [];
    let at = 0;
    let found = runs[0];
    for (const run of runs) {
      if (at < pos.offset) found = run;
      at += [...run.text].length;
    }
    return found;
  };
  /** The run whose formatting the selection (or the caret) shows. */
  const shownRun = () => {
    const sel = current();
    return runAt(sel.collapsed ? sel.start : { id: sel.start.id, offset: sel.start.offset + 1 });
  };

  let pendingEdits = 0;
  const queueEdit = <T,>(task: () => Promise<T>) => {
    pendingEdits++;
    return session.run(task).finally(() => { pendingEdits--; });
  };
  /** Sends a request and redraws; `caret` (a command result) or the previous selection is restored. Resolves with the
   *  command results, or undefined when nothing was sent or the engine refused it (reported). */
  const send = (request: unknown | (() => unknown), keep?: { anchor: Pos; focus: Pos }) => queueEdit(async () => {
    const body = typeof request === 'function' ? request() : request;
    if (body === null || body === undefined) return undefined;
    const focused = document.activeElement === surface;
    const selection = keep ?? domSelection() ?? saved;
    let result: unknown;
    try {
      result = await session.apply(body);
    } catch (error) {
      notify(message(error), 'warn');
      return undefined;
    }
    const results = Array.isArray(result) ? result : [result];
    const caret = [...results].reverse().find((r) => r && typeof r === 'object' && 'caret' in r) as { caret: Pos } | undefined;
    draw(await session.snapshot<DocSnapshot>());
    if (focused) surface.focus({ preventScroll: true });
    if (caret) select({ anchor: caret.caret, focus: caret.caret });
    else if (selection) select(selection);
    return results as Record<string, unknown>[];
  });
  const historyStep = (redo: boolean) => queueEdit(async () => {
    const status = redo ? await session.redo() : await session.undo();
    if (!status.changed) return;
    pending = {};
    const next = await session.snapshot<DocSnapshot>();
    draw(next);
    if (next.selection) select(next.selection);
    else if (saved) select(saved);
  });
  const undo = () => historyStep(false);
  const redo = () => historyStep(true);
  const history = historyControls(session, undo, redo);
  /** Reads (find) go to the engine without counting as an edit. */
  const read = <T,>(request: unknown) => session.run(async () => {
    const result = await json<T | T[]>('editApply', session.id, JSON.stringify(request));
    return (Array.isArray(result) ? result[0] : result) as T;
  });

  // Commands built from the selection at the time they run (earlier commands have been drawn by then).
  const insertText = (text: string, typing: boolean) => send(() => {
    const sel = current();
    const marks = Object.keys(pending).length ? pending : undefined;
    return { command: 'insert_text', at: sel.start, ...(sel.collapsed ? {} : { to: sel.end }), text, typing: typing && sel.collapsed,
      ...(marks ? { marks } : {}) };
  });
  const segment = (text: string, granularity: 'grapheme' | 'word') =>
    [...new Intl.Segmenter(language, { granularity }).segment(text)];
  const deleteContent = (type: string) => send(() => {
    const sel = current();
    if (!sel.collapsed) return { command: 'delete', from: sel.start, to: sel.end };
    if (type === 'deleteSelection') return null;
    const at = sel.start;
    const text = paragraphText(at.id);
    const chars = [...text];
    const backward = /Backward$/.test(type);
    // Code point offset ↔ UTF-16 index, for segmenting.
    const utf16 = chars.slice(0, at.offset).join('').length;
    if (backward) {
      if (at.offset === 0) {
        const p = blocks.get(at.id)!;
        // Backspace at the start of a heading or list item makes it normal text first.
        if (p.style !== 'normal') return { command: 'set_paragraph_style', ids: [at.id], style: 'normal' };
        const previous = order[index(at.id) - 1];
        // Only a paragraph directly before it joins (not across a table, picture or cell border).
        const prevNode = surface.querySelector(`[data-para][data-id="${previous}"]`);
        const own = surface.querySelector(`[data-para][data-id="${at.id}"]`);
        if (previous === undefined || !prevNode || !own || !adjacent(prevNode, own)) return null;
        return { command: 'delete', from: { id: previous, offset: [...paragraphText(previous)].length }, to: at };
      }
      let start = 0;
      if (type === 'deleteContentBackward') {
        start = segment(text, 'grapheme').filter((s) => s.index < utf16).at(-1)?.index ?? 0;
      } else if (type === 'deleteWordBackward') {
        const parts = segment(text, 'word').filter((s) => s.index < utf16);
        const word = parts.reverse().find((s) => s.isWordLike);
        start = word?.index ?? 0;
      }
      return { command: 'delete', from: { id: at.id, offset: [...text.slice(0, start)].length }, to: at };
    }
    if (at.offset >= chars.length) {
      const next = order[index(at.id) + 1];
      const nextNode = surface.querySelector(`[data-para][data-id="${next}"]`);
      const own = surface.querySelector(`[data-para][data-id="${at.id}"]`);
      if (next === undefined || !nextNode || !own || !adjacent(own, nextNode)) return null;
      return { command: 'delete', from: at, to: { id: next, offset: 0 } };
    }
    let end = text.length;
    if (type === 'deleteContentForward') {
      const s = segment(text, 'grapheme').find((x) => x.index >= utf16);
      end = s ? s.index + s.segment.length : text.length;
    } else if (type === 'deleteWordForward') {
      const word = segment(text, 'word').find((s) => s.index >= utf16 && s.isWordLike);
      end = word ? word.index + word.segment.length : text.length;
    }
    return { command: 'delete', from: at, to: { id: at.id, offset: [...text.slice(0, end)].length } };
  });
  /** Two paragraphs with nothing but list structure between them (no table, picture or break), in the same
   *  table cell or both outside tables. */
  const adjacent = (a: Element, b: Element) => {
    if (a.closest('td') !== b.closest('td')) return false;
    const all = [...surface.querySelectorAll('[data-para], .doc-table, .doc-image, .doc-break')];
    return all.indexOf(b) === all.indexOf(a) + 1;
  };
  const split = () => send(() => {
    const sel = current();
    return { command: 'split_paragraph', at: sel.start, ...(sel.collapsed ? {} : { to: sel.end }) };
  });

  type Toggle = 'bold' | 'italic' | 'underline' | 'strike';
  const markState = (mark: Toggle) => {
    const sel = current();
    if (sel.collapsed && pending[mark] !== undefined) return pending[mark]!;
    return !!shownRun()?.[mark];
  };
  /** Formatting for the selection, or for what is typed next at the caret. */
  const applyMarks = (marks: Marks) => {
    const sel = current();
    if (sel.collapsed) {
      pending = { ...pending, ...marks };
      updateTools();
      return;
    }
    return send({ command: 'apply_text_style', from: sel.start, to: sel.end, ...marks }, { anchor: sel.anchor, focus: sel.focus });
  };
  const toggleMark = (mark: Toggle) => applyMarks({ [mark]: !markState(mark) });
  const currentSize = () => (current().collapsed && pending.size) || shownRun()?.size || 12;
  const currentColor = () => (current().collapsed && pending.color !== undefined ? (pending.color === 'none' ? null : pending.color) : shownRun()?.color ?? null);
  const currentHighlight = () => (current().collapsed && pending.highlight !== undefined
    ? (pending.highlight === 'none' ? null : pending.highlight) : shownRun()?.highlight ?? null);
  const setSize = (size: number) => applyMarks({ size: Math.min(400, Math.max(1, Math.round(size * 2) / 2)) });
  const stepSize = (up: boolean) => {
    const now = currentSize();
    const next = up ? FONT_SIZES.find((s) => s > now) ?? now + 12 : [...FONT_SIZES].reverse().find((s) => s < now) ?? Math.max(1, now - 1);
    return setSize(next);
  };
  const setStyle = (style: string) => {
    const sel = current();
    return send({ command: 'set_paragraph_style', ids: selectedIds(), style }, { anchor: sel.anchor, focus: sel.focus });
  };
  const toggleList = (style: 'bullet_list' | 'numbered_list') => {
    const ids = selectedIds();
    const all = ids.every((id) => blocks.get(id)?.style === style);
    return setStyle(all ? 'normal' : style);
  };
  const align = (alignment: string) => {
    const sel = current();
    return send({ command: 'set_alignment', ids: selectedIds(), alignment }, { anchor: sel.anchor, focus: sel.focus });
  };

  // Pictures, signatures and stamps go in after the paragraph with the caret (after its table, in a cell).
  const anchorBlock = () => {
    const id = current().start.id;
    return cells.get(id)?.table ?? id;
  };
  const insertPicture = async (mime: string, bytes: Uint8Array, alt: string, widthPt?: number) => {
    const results = await send({ command: 'insert_image', after_id: anchorBlock(), picture: { mime, data: base64(bytes), alt,
      ...(widthPt ? { width_pt: Math.round(widthPt * 10) / 10 } : {}) } });
    const id = results?.[0]?.id;
    if (typeof id === 'number') {
      selectPicture(id);
      surface.querySelector(`.doc-image[data-id="${id}"]`)?.scrollIntoView({ block: 'nearest' });
    }
  };
  const pictureInput = el('input', { type: 'file', accept: 'image/png,image/jpeg,image/gif,image/webp,image/bmp', hidden: true });
  pictureInput.addEventListener('change', () => attempt(async () => {
    const chosen = pictureInput.files?.[0];
    pictureInput.value = '';
    if (!chosen) return;
    const { mime, bytes } = await pictureBytes(chosen);
    await insertPicture(mime, bytes, chosen.name.replace(/\.[^.]+$/, ''));
  }));
  const choosePicture = () => {
    if (!snap.editable) return;
    pictureInput.click();
  };
  const insertMark = async (start?: 'signature' | 'stamp') => {
    if (!snap.editable) return;
    const keep = current();
    const mark = await chooseMark(start ? { start } : {});
    if (!mark) return;
    saved = { anchor: keep.anchor, focus: keep.focus };
    await insertPicture('image/png', mark.png, mark.title || t(mark.recipe.kind === 'stamp' ? 'doc.stamp' : 'doc.signature'),
      (mark.widthMm * 72) / 25.4);
  };
  const selectPicture = (id: number | null) => {
    selectedPicture = id;
    surface.querySelectorAll('.doc-image').forEach((f) => f.classList.toggle('selected', (f as HTMLElement).dataset.id === String(id)));
    if (id !== null) showInspector();
    showContext();
  };
  const removePicture = (id: number) => {
    selectedPicture = null;
    return send({ command: 'remove_object', id });
  };

  // Tables: a grid of empty cells after the caret's paragraph; then commands on the caret's (or selection's) cells.
  const insertTable = () => {
    if (!snap.editable) return;
    const keep = current();
    const rows = numberField({ value: 3, min: 1, max: 100, label: t('slides.rows'), onChange: () => {} });
    const columns = numberField({ value: 3, min: 1, max: 32, label: t('slides.columns'), onChange: () => {} });
    const ok = el('button', { type: 'submit', className: 'pill-button', textContent: t('marks.insert') });
    const cancel = el('button', { type: 'button', className: 'tool with-text', textContent: t('common.cancel') });
    const form = el('form', { className: 'slide-dialog-form' }, el('h2', { textContent: t('doc.insertTable') }),
      pair(rows, columns), el('div', { className: 'dialog-actions' }, cancel, ok));
    const dialog = el('dialog', { className: 'slide-dialog doc-table-dialog', aria: { label: t('doc.insertTable') } }, form);
    dialog.addEventListener('close', () => dialog.remove());
    cancel.onclick = () => dialog.close();
    form.onsubmit = async (e) => {
      e.preventDefault();
      dialog.close();
      saved = { anchor: keep.anchor, focus: keep.focus };
      const grid = Array.from({ length: rows.value() }, () => Array.from({ length: columns.value() }, () => ''));
      const results = await send({ command: 'insert_table', after_id: anchorBlock(), rows: grid });
      const id = results?.[0]?.id;
      const first = typeof id === 'number' ? tables.get(id)?.rows[0]?.[0]?.paragraphs[0]?.id : undefined;
      if (first !== undefined) {
        surface.focus({ preventScroll: true });
        select({ anchor: { id: first, offset: 0 }, focus: { id: first, offset: 0 } });
      }
    };
    document.body.append(dialog);
    showAttached(dialog);
  };
  /** The table cells the selection spans: its table and the rectangle from the start cell to the end cell. */
  const tableSelection = () => {
    const sel = current();
    const a = cells.get(sel.start.id);
    if (!a) return null;
    const b = cells.get(sel.end.id);
    const table = tables.get(a.table)!;
    const end = b && b.table === a.table ? b : a;
    const cell = table.rows[a.row][a.col];
    return { table, place: a, cell, top: Math.min(a.row, end.row), left: Math.min(a.col, end.col),
      bottom: Math.max(a.row + cell.rowSpan - 1, end.row), right: Math.max(a.col + cell.colSpan - 1, end.col) };
  };
  const tableCommand = (make: (t: NonNullable<ReturnType<typeof tableSelection>>) => unknown) => {
    const where = tableSelection();
    if (!where || !snap.editable) return;
    const sel = current();
    return send(make(where), { anchor: sel.start, focus: sel.start });
  };
  const structure = (axis: 'row' | 'column', operation: 'insert' | 'delete', after: boolean) => tableCommand(({ table, place, cell }) => ({
    command: 'edit_table_structure', id: table.id, axis, operation,
    index: axis === 'row' ? place.row + (after ? cell.rowSpan : 0) : place.col + (after ? cell.colSpan : 0),
  }));
  const mergeCells = () => tableCommand(({ table, top, left, bottom, right }) =>
    top === bottom && left === right ? null : { command: 'merge_table_cells', id: table.id, top, left, bottom, right });
  const splitCell = () => tableCommand(({ table, place, cell }) =>
    cell.rowSpan > 1 || cell.colSpan > 1 ? { command: 'split_table_cell', id: table.id, row: place.row, col: place.col } : null);
  const deleteTable = () => {
    const where = tableSelection();
    if (!where || !snap.editable) return;
    return send({ command: 'remove_object', id: where.table.id });
  };
  const tableItems = (): MenuItem[] => {
    const where = tableSelection();
    const off = !where || !snap.editable;
    const merged = !!where && (where.cell.rowSpan > 1 || where.cell.colSpan > 1);
    const many = !!where && (where.top !== where.bottom || where.left !== where.right);
    return [
      { label: t('doc.insertTable'), icon: 'borderAll', run: insertTable, disabled: !snap.editable }, SEP,
      { label: t('insert.rowAbove'), icon: 'insertRow', run: () => structure('row', 'insert', false), disabled: off },
      { label: t('insert.rowBelow'), icon: 'insertRow', run: () => structure('row', 'insert', true), disabled: off },
      { label: t('insert.columnLeft'), icon: 'insertColumn', run: () => structure('column', 'insert', false), disabled: off },
      { label: t('insert.columnRight'), icon: 'insertColumn', run: () => structure('column', 'insert', true), disabled: off }, SEP,
      { label: t('doc.deleteRow'), icon: 'deleteRow', run: () => structure('row', 'delete', false), disabled: off },
      { label: t('doc.deleteColumn'), icon: 'deleteColumn', run: () => structure('column', 'delete', false), disabled: off },
      { label: t('doc.mergeCells'), icon: 'merge', run: mergeCells, disabled: off || !many },
      { label: t('doc.splitCell'), run: splitCell, disabled: off || !merged },
      { label: t('doc.deleteTable'), run: deleteTable, disabled: off },
    ];
  };

  // Page setup: paper size, orientation and margins for the whole document.
  const setPage = (page: DocPage) => send({ command: 'set_page_setup', width_mm: page.widthMm, height_mm: page.heightMm,
    margin_top_mm: page.marginTopMm, margin_right_mm: page.marginRightMm, margin_bottom_mm: page.marginBottomMm,
    margin_left_mm: page.marginLeftMm });
  const paperName = (page: DocPage) => {
    const [w, h] = [Math.min(page.widthMm, page.heightMm), Math.max(page.widthMm, page.heightMm)];
    return PAPER_SIZES.find(([, pw, ph]) => Math.abs(pw - w) < 1 && Math.abs(ph - h) < 1)?.[0] ?? t('doc.customSize');
  };
  const landscape = (page: DocPage) => page.widthMm > page.heightMm;

  // Review of tracked changes.
  let showMarkup = true;
  const review = (request: unknown) => send(request);
  const accept = (id: number) => review({ command: 'accept_revision', id });
  const reject = (id: number) => review({ command: 'reject_revision', id });
  const acceptAll = () => review([{ command: 'resolve_all_revisions', accept: true }, ...(snap.trackChanges ? [{ command: 'set_track_changes', on: false }] : [])]);
  const rejectAll = () => review([{ command: 'resolve_all_revisions', accept: false }, ...(snap.trackChanges ? [{ command: 'set_track_changes', on: false }] : [])]);
  const stopTracking = () => review({ command: 'set_track_changes', on: false });
  const revealRevision = (id: number) => {
    const spans = [...surface.querySelectorAll<HTMLElement>(`[data-revision="${id}"]`)];
    spans[0]?.scrollIntoView({ block: 'center' });
    spans.forEach((s) => {
      s.classList.add('flash');
      setTimeout(() => s.classList.remove('flash'), 900);
    });
  };
  const reviewItems = (): MenuItem[] => [
    { label: t('doc.acceptAll'), icon: 'check', run: acceptAll, disabled: !snap.revisions.length },
    { label: t('doc.rejectAll'), icon: 'close', run: rejectAll, disabled: !snap.revisions.length },
    { label: t('doc.showChanges'), checked: showMarkup, run: () => setMarkup(!showMarkup), disabled: !snap.revisions.length },
    { label: t('doc.stopTracking'), run: stopTracking, disabled: !snap.trackChanges },
  ];
  const setMarkup = (on: boolean) => {
    showMarkup = on;
    surface.classList.toggle('final', !on);
    markupCheck.checked = on;
  };

  // Find and replace: a bar above the page. Matches come from the engine (all paragraphs, table cells included);
  // the current one is selected, the others are marked where the browser supports custom highlights.
  const findInput = el('input', { type: 'search', placeholder: t('xls.find'), aria: { label: t('xls.find') }, spellcheck: false });
  const replaceInput = el('input', { type: 'text', placeholder: t('xls.replaceWith'), aria: { label: t('xls.replaceWith') }, spellcheck: false });
  const caseBox = el('input', { type: 'checkbox' });
  const findStatus = el('span', { className: 'find-status', aria: { live: 'polite' } });
  const findPrev = tool('prev', t('xls.findPrevious'), () => go(-1));
  const findNext = tool('next', t('xls.findNext'), () => go(1));
  const replaceOne = el('button', { type: 'button', className: 'tool with-text', textContent: t('xls.replace') });
  const replaceEvery = el('button', { type: 'button', className: 'tool with-text', textContent: t('xls.replaceAll') });
  const closeFind = tool('close', t('files.close'), () => hideFind());
  const findBar = el('div', { className: 'find-bar doc-find-bar', role: 'search', hidden: true },
    findInput, findPrev, findNext, findStatus,
    el('label', { className: 'xls-check' }, caseBox, el('span', { textContent: t('doc.matchCase') })),
    replaceInput, replaceOne, replaceEvery, closeFind);
  let matches: Match[] = [];
  let matchIndex = -1;
  const highlights = (globalThis as { CSS?: { highlights?: Map<string, unknown> } }).CSS?.highlights;
  const Highlight = (globalThis as { Highlight?: new (...ranges: Range[]) => unknown }).Highlight;
  const markMatches = () => {
    if (!highlights || !Highlight) return;
    const all = matches.map((m) => domRange({ id: m.id, offset: m.offset }, { id: m.id, offset: m.offset + m.length })).filter((r): r is Range => !!r);
    highlights.set('doc-find', new Highlight(...all));
    const now = matches[matchIndex];
    const range = now && domRange({ id: now.id, offset: now.offset }, { id: now.id, offset: now.offset + now.length });
    if (range) highlights.set('doc-find-current', new Highlight(range));
    else highlights.delete('doc-find-current');
  };
  const showMatch = () => {
    const now = matches[matchIndex];
    findStatus.textContent = !findInput.value ? '' : matches.length
      ? t('doc.matchOf', { index: number(matchIndex + 1), count: number(matches.length) }) : t('doc.noMatches');
    replaceOne.disabled = !now || !snap.editable;
    replaceEvery.disabled = !matches.length || !snap.editable;
    findPrev.disabled = findNext.disabled = matches.length < 2;
    markMatches();
    if (!now) return;
    saved = { anchor: { id: now.id, offset: now.offset }, focus: { id: now.id, offset: now.offset + now.length } };
    surface.querySelector(`[data-para][data-id="${now.id}"]`)?.scrollIntoView({ block: 'nearest' });
    if (!highlights) select(saved);
  };
  const runFind = async (keep = false) => {
    const text = findInput.value;
    if (!text) {
      matches = [];
      matchIndex = -1;
      highlights?.delete('doc-find');
      highlights?.delete('doc-find-current');
      showMatch();
      return;
    }
    const result = await read<{ matches: Match[] }>({ command: 'find', text, match_case: caseBox.checked, limit: 1000 });
    // Matches in merged-away cells are not drawn.
    matches = result.matches.filter((m) => blocks.has(m.id));
    if (!keep) {
      // Start at the first match after the caret.
      const sel = current();
      matchIndex = Math.max(0, matches.findIndex((m) => before(sel.start, { id: m.id, offset: m.offset })));
    }
    matchIndex = matches.length ? Math.min(Math.max(matchIndex, 0), matches.length - 1) : -1;
    showMatch();
  };
  const go = (step: number) => {
    if (!matches.length) return;
    matchIndex = (matchIndex + step + matches.length) % matches.length;
    showMatch();
  };
  let findTimer = 0;
  findInput.addEventListener('input', () => {
    clearTimeout(findTimer);
    findTimer = window.setTimeout(() => void runFind(), 150);
  });
  caseBox.addEventListener('change', () => void runFind());
  findInput.addEventListener('keydown', (e) => {
    if (e.key === 'Enter') {
      e.preventDefault();
      go(e.shiftKey ? -1 : 1);
    } else if (e.key === 'Escape') {
      e.preventDefault();
      hideFind();
    }
  });
  replaceInput.addEventListener('keydown', (e) => {
    if (e.key === 'Enter') {
      e.preventDefault();
      replaceCurrent();
    } else if (e.key === 'Escape') {
      e.preventDefault();
      hideFind();
    }
  });
  const replaceCurrent = async () => {
    const now = matches[matchIndex];
    if (!now) return;
    await send({ command: 'replace_range', id: now.id, offset: now.offset, length: now.length, text: replaceInput.value });
    await runFind(true);
  };
  const replaceAll = async () => {
    if (!findInput.value) return;
    const results = await send({ command: 'replace_text', find: findInput.value, replace: replaceInput.value, match_case: caseBox.checked });
    const count = results?.[0]?.replaced;
    if (typeof count === 'number') notify(t('doc.replaced', { count: number(count) }));
    await runFind();
  };
  replaceOne.addEventListener('click', () => attempt(replaceCurrent));
  replaceEvery.addEventListener('click', () => attempt(replaceAll));
  const openFind = () => {
    findBar.hidden = false;
    const sel = current();
    if (!sel.collapsed && sel.start.id === sel.end.id) {
      findInput.value = [...paragraphText(sel.start.id)].slice(sel.start.offset, sel.end.offset).join('');
    }
    findInput.focus();
    findInput.select();
    void runFind();
  };
  const hideFind = () => {
    findBar.hidden = true;
    highlights?.delete('doc-find');
    highlights?.delete('doc-find-current');
    surface.focus({ preventScroll: true });
    if (saved) select(saved);
  };

  surface.addEventListener('beforeinput', (e) => {
    const type = e.inputType;
    if (type === 'insertCompositionText' || type === 'deleteCompositionText' || type === 'insertFromComposition') return;
    e.preventDefault();
    if (!snap.editable) return;
    if (type === 'insertText' || type === 'insertReplacementText') {
      const text = e.data ?? e.dataTransfer?.getData('text/plain') ?? '';
      if (text) insertText(text, type === 'insertText');
    } else if (type === 'insertParagraph' || type === 'insertLineBreak') {
      split();
    } else if (type === 'insertFromPaste' || type === 'insertFromDrop') {
      const text = e.dataTransfer?.getData('text/plain') ?? '';
      if (text) insertText(text, false);
    } else if (type.startsWith('delete')) {
      deleteContent(type === 'deleteByCut' || type === 'deleteByDrag' || type === 'deleteContent' ? 'deleteSelection' : type);
    } else if (type === 'historyUndo') {
      undo();
    } else if (type === 'historyRedo') {
      redo();
    } else if (type === 'formatBold') {
      toggleMark('bold');
    } else if (type === 'formatItalic') {
      toggleMark('italic');
    } else if (type === 'formatUnderline') {
      toggleMark('underline');
    } else if (type === 'formatStrikeThrough') {
      toggleMark('strike');
    }
  });
  // Input methods change the page while composing; the composed text then goes to the engine and the page is redrawn.
  surface.addEventListener('compositionstart', () => {
    const sel = current();
    composing = { anchor: sel.start, focus: sel.end };
  });
  surface.addEventListener('compositionend', (e) => {
    const range = composing;
    composing = null;
    if (!range) return;
    // The browser may have changed both paragraph and table-cell DOM during composition, even when it was cancelled.
    for (const id of order.slice(index(range.anchor.id), index(range.focus.id) + 1)) {
      const cell = cells.get(id);
      rendered.delete(cell ? 'table:' + cell.table : 'paragraph:' + id);
    }
    if (!e.data) {
      void session.run(async () => { draw(snap); select(range); });
      return;
    }
    send({ command: 'insert_text', at: range.anchor, ...(range.anchor.id === range.focus.id && range.anchor.offset === range.focus.offset
      ? {} : { to: range.focus }), text: e.data ?? '' });
  });
  const shortcuts = (e: KeyboardEvent) => {
    if (!isMod(e)) return false;
    const key = e.key.toLowerCase();
    if (key === 'f' || (key === 'h' && !MAC)) openFind();
    else if (key === '.' && e.shiftKey || key === '>') stepSize(true);
    else if (key === ',' && e.shiftKey || key === '<') stepSize(false);
    else return false;
    e.preventDefault();
    return true;
  };
  surface.addEventListener('keydown', (e) => {
    if (selectedPicture !== null && (e.key === 'Backspace' || e.key === 'Delete')) {
      e.preventDefault();
      if (snap.editable) removePicture(selectedPicture);
      return;
    }
    if (selectedPicture !== null && e.key === 'Escape') {
      selectPicture(null);
      return;
    }
    if (shortcuts(e) || !isMod(e)) return;
    const key = e.key.toLowerCase();
    if (key === 'z') e.shiftKey ? redo() : undo();
    else if (key === 'y' && !MAC) redo();
    else if (key === 'b') toggleMark('bold');
    else if (key === 'i') toggleMark('italic');
    else if (key === 'u') toggleMark('underline');
    else return;
    e.preventDefault();
  });
  surface.addEventListener('cut', (e) => {
    e.preventDefault();
    e.clipboardData?.setData('text/plain', document.getSelection()?.toString() ?? '');
    if (snap.editable) deleteContent('deleteSelection');
  });
  surface.addEventListener('dragstart', (e) => e.preventDefault());
  const onSelection = () => {
    if (restoring || composing) return;
    const sel = domSelection();
    if (!sel) return;
    const same = (a: Pos, b: Pos) => a.id === b.id && a.offset === b.offset;
    // Redrawing restores the selection, and the browser reports that later: only a real move counts.
    const moved = !saved || !same(sel.anchor, saved.anchor) || !same(sel.focus, saved.focus);
    if (saved && !same(sel.anchor, saved.anchor)) pending = {};
    saved = sel;
    if (moved && selectedPicture !== null) selectPicture(null);
    updateTools();
    showContext();
  };
  document.addEventListener('selectionchange', onSelection);

  // Toolbar (as DOC42 on the Mac): history and print | zoom | style, font, size | B I U S, text colour, highlight |
  // alignment | lists | table, picture, signature | find | word count.
  let pageCount: (() => void) | undefined;
  const zoom = zoomControl([50, 75, 90, 100, 125, 150, 200], 100, (z) => {
    pageWrap.style.zoom = String(z / 100);
    rulers.update(snap.page, z / 100);
    pageCount?.();
  }, false, () => fitPageWidth(canvas, pageWrap, surface));
  const keepFocus = <T extends HTMLElement>(b: T) => {
    b.addEventListener('mousedown', (e) => e.preventDefault());
    return b;
  };
  const styleLabelNode = el('span', { className: 'style-label', textContent: t('format.normal') });
  const styleButton = keepFocus(el('button', { type: 'button', className: 'tool with-text style-button', title: t('format.style'),
    aria: { label: t('format.style') } }, styleLabelNode, icon('down', 'icon small')));
  const styleItems = (): MenuItem[] => {
    const now = blocks.get(current().start.id)?.style;
    return STYLE_NAMES.map((name) => ({ label: styleLabel(name), checked: now === name, radio: true, run: () => setStyle(name) }));
  };
  dropdown(styleButton, styleItems, { label: t('format.style') });
  // Font: the document's own fonts first, then the suite's library by category, each drawn in its own letters from
  // outline previews (no font is downloaded to show the menu; choosing one loads it).
  const fontLabelNode = el('span', { className: 'style-label', textContent: 'Arial' });
  const fontButton = keepFocus(el('button', { type: 'button', className: 'tool with-text style-button font-button', title: t('format.font'),
    aria: { label: t('format.font') } }, fontLabelNode, icon('down', 'icon small')));
  let fontMenu: { library: LibraryFont[]; previews: Record<string, FontPreview> } | null = null;
  const currentFont = () => {
    const sel = current();
    if (sel.collapsed && pending.font) return pending.font;
    return shownRun()?.font || 'Arial';
  };
  const setFont = (font: string) => {
    void loadDocumentFonts([{ font, text: [...blocks.values()].map((p) => p.runs.map((r) => r.text).join('')).join('\n') }], surface);
    return applyMarks({ font });
  };
  const fontItems = (): MenuItem[] => {
    const now = currentFont();
    const used = [...new Set([now, ...[...blocks.values()].flatMap((p) => p.runs.map((r) => r.font || 'Arial'))])].sort();
    const items: MenuItem[] = [{ heading: t('format.fontsInDocument') }];
    for (const family of used) items.push({ label: family, checked: family === now, radio: true, run: () => setFont(family) });
    if (!fontMenu) {
      items.push(SEP, { label: t('format.fontsLoading'), disabled: true });
      return items;
    }
    for (const category of FONT_CATEGORIES) {
      const fonts = fontMenu.library.filter((f) => f.category === category);
      if (!fonts.length) continue;
      items.push(SEP, { heading: t(`format.fontCategory.${category}`) });
      for (const font of fonts) {
        const preview = fontMenu.previews[font.id];
        items.push({ label: font.name, checked: font.name === now, radio: true, run: () => setFont(font.name),
          hint: font.metric[0] ? `≈ ${font.metric[0]}` : undefined,
          preview: preview ? () => fontPreviewNode(preview, font.name) : undefined });
      }
    }
    return items;
  };
  fontButton.addEventListener('click', () => {
    if (fontMenu) return;
    // The first opening shows the document's fonts at once and the library as soon as its catalogue arrives.
    void Promise.all([fontLibrary(), fontPreviews()]).then(([library, previews]) => {
      fontMenu = { library: library.fonts, previews };
      if (openMenus[0]?.anchor === fontButton) showMenu(fontItems(), fontButton, 0, { focus: 'first', label: t('format.font') });
    }, (error) => notify(message(error), 'warn'));
  }, true);
  dropdown(fontButton, fontItems, { label: t('format.font') });
  const sizeLabelNode = el('span', { className: 'style-label', textContent: '12' });
  const sizeButton = keepFocus(el('button', { type: 'button', className: 'tool with-text style-button size-button', title: t('doc.fontSize'),
    aria: { label: t('doc.fontSize') } }, sizeLabelNode, icon('down', 'icon small')));
  const sizeItems = (): MenuItem[] => {
    const now = currentSize();
    return [
      { label: t('doc.bigger'), icon: 'plus', shortcut: MAC ? '⇧⌘.' : 'Ctrl+Shift+.', run: () => stepSize(true) },
      { label: t('doc.smaller'), icon: 'minus', shortcut: MAC ? '⇧⌘,' : 'Ctrl+Shift+,', run: () => stepSize(false) }, SEP,
      ...FONT_SIZES.map((size) => ({ label: number(size), checked: size === now, radio: true, run: () => setSize(size) })),
    ];
  };
  dropdown(sizeButton, sizeItems, { label: t('doc.fontSize') });
  const boldButton = toggleTool('bold', `${t('format.bold')} (${shortcut('B')})`, () => toggleMark('bold'));
  const italicButton = toggleTool('italic', `${t('format.italic')} (${shortcut('I')})`, () => toggleMark('italic'));
  const underlineButton = toggleTool('underline', `${t('format.underline')} (${shortcut('U')})`, () => toggleMark('underline'));
  const strikeButton = toggleTool('strike', t('doc.strike'), () => toggleMark('strike'));
  const colorTool = keepFocus(colorButton({ icon: 'textColor', label: t('slides.textColor'), value: null, allowNone: true,
    onChange: (v) => applyMarks({ color: v ?? 'none' }) }));
  const highlightTool = keepFocus(colorButton({ icon: 'highlighter', label: t('doc.highlight'), value: null, allowNone: true,
    onChange: (v) => applyMarks({ highlight: v ?? 'none' }) }));
  const alignments: [string, string, string][] = [['left', 'alignLeft', 'format.alignLeft'], ['center', 'alignCenter', 'format.alignCenter'],
    ['right', 'alignRight', 'format.alignRight'], ['justify', 'alignJustify', 'format.justify']];
  const alignButtons = alignments.map(([value, iconName, label]) => toggleTool(iconName, t(label), () => align(value)));
  const bulletButton = toggleTool('bulletList', t('format.bulletList'), () => toggleList('bullet_list'));
  const numberedButton = toggleTool('numberedList', t('format.numberedList'), () => toggleList('numbered_list'));
  const tableButton = keepFocus(tool('borderAll', t('doc.table'), () => {}));
  dropdown(tableButton, tableItems, { label: t('doc.table') });
  const pictureButton = keepFocus(tool('picture', t('doc.insertPicture'), choosePicture));
  const signButton = keepFocus(tool('sign', t('marks.title'), () => insertMark()));
  const findButton = keepFocus(tool('search', `${t('xls.findReplace')} (${shortcut('F')})`, openFind));
  const words = el('span', {});
  const stats = () => showStats([
    [t('stats.words'), number(snap.stats.words)], [t('stats.characters'), number(snap.stats.characters)],
    [t('stats.paragraphs'), number(snap.stats.paragraphs)], [t('stats.format'), kind.toUpperCase()],
    [t('pdf.fileSize'), bytesText(file.bytes.length)],
  ]);
  const statsButton = tool('stats', t('stats.title'), stats, words);
  const editingControls = [styleButton, fontButton, sizeButton, boldButton, italicButton, underlineButton, strikeButton, colorTool,
    highlightTool, ...alignButtons, bulletButton, numberedButton, tableButton, pictureButton, signButton];

  // Inspector: Text and Page always; Table or Picture for the selection; Review when there are tracked changes.
  /** A number field in an inspector row: the row shows the label, the input keeps it as its accessible name. */
  const named = <T extends HTMLElement>(field: T, label: string) => {
    field.querySelector('input')?.setAttribute('aria-label', label);
    return field;
  };
  const sizeField = named(numberField({ value: 12, min: 1, max: 400, step: 0.5, unit: 'pt', onChange: (v) => setSize(v) }), t('doc.fontSize'));
  const colorField = colorWell({ label: t('slides.textColor'), value: null, allowNone: true, onChange: (v) => applyMarks({ color: v ?? 'none' }) });
  const highlightField = colorWell({ label: t('doc.highlight'), value: null, allowNone: true, onChange: (v) => applyMarks({ highlight: v ?? 'none' }) });
  const textSection = section(t('doc.text'), [row(t('doc.fontSize'), sizeField), row(t('slides.textColor'), colorField),
    row(t('doc.highlight'), highlightField)]);
  const mm = (label: string, key: keyof DocPage, min: number, max: number) => numberField({ value: 0, min, max, step: 0.5, digits: 1, unit: 'mm',
    label, onChange: (v) => {
      const next = { ...snap.page, [key]: v };
      return setPage(next);
    } });
  const widthField = mm(t('doc.width'), 'widthMm', 25, 600);
  const heightField = mm(t('doc.height'), 'heightMm', 25, 600);
  const topField = mm(t('doc.top'), 'marginTopMm', 0, 300);
  const bottomField = mm(t('doc.bottom'), 'marginBottomMm', 0, 300);
  const leftField = mm(t('doc.left'), 'marginLeftMm', 0, 300);
  const rightField = mm(t('doc.right'), 'marginRightMm', 0, 300);
  const paperLabel = el('span', { className: 'style-label' });
  const paperButton = el('button', { type: 'button', className: 'tool with-text style-button paper-button', aria: { label: t('doc.paperSize') } },
    paperLabel, icon('down', 'icon small'));
  dropdown(paperButton, () => PAPER_SIZES.map(([name, w, h]) => ({ label: name, hint: `${number(w)} × ${number(h)} mm`, radio: true,
    checked: paperName(snap.page) === name,
    run: () => setPage({ ...snap.page, ...(landscape(snap.page) ? { widthMm: h, heightMm: w } : { widthMm: w, heightMm: h }) }) })),
  { label: t('doc.paperSize') });
  const orientation = segmented<'portrait' | 'landscape'>({ value: 'portrait', label: t('doc.orientation'), items: [
    { value: 'portrait', label: t('doc.portrait') }, { value: 'landscape', label: t('doc.landscape') }],
  onChange: (v) => {
    if ((v === 'landscape') === landscape(snap.page)) return;
    const p = snap.page;
    return setPage({ ...p, widthMm: p.heightMm, heightMm: p.widthMm });
  } });
  const pageSection = section(t('doc.page'), [row(t('doc.paperSize'), paperButton), row(t('doc.orientation'), orientation),
    row(t('doc.size'), pair(widthField, heightField)), row(t('doc.margins'), pair(topField, bottomField)), row('', pair(leftField, rightField))],
  { collapsed: true });
  pageSection.classList.add('doc-page-section');
  const showPage = () => {
    const p = snap.page;
    paperLabel.textContent = paperName(p);
    orientation.set(landscape(p) ? 'landscape' : 'portrait');
    widthField.set(p.widthMm);
    heightField.set(p.heightMm);
    topField.set(p.marginTopMm);
    bottomField.set(p.marginBottomMm);
    leftField.set(p.marginLeftMm);
    rightField.set(p.marginRightMm);
    pageSection.querySelectorAll<HTMLInputElement | HTMLButtonElement>('input, button:not(.kit-section-header)')
      .forEach((c) => (c.disabled = !snap.editable));
  };
  const contextHost = el('div', { className: 'doc-context' });
  const reviewHost = el('div', { className: 'doc-review-host' });
  const markupCheck = el('input', { type: 'checkbox', checked: true });
  markupCheck.addEventListener('change', () => setMarkup(markupCheck.checked));
  const showReview = () => {
    if (!snap.revisions.length && !snap.trackChanges) return reviewHost.replaceChildren();
    const list = el('ol', { className: 'doc-revisions' }, ...snap.revisions.slice(0, 200).map((r) => {
      const acceptButton = tool('check', t('doc.accept'), () => accept(r.id));
      const rejectButton = tool('close', t('doc.reject'), () => reject(r.id));
      const when = r.date ? new Date(r.date) : null;
      const item = el('li', { className: `doc-revision ${r.insertion ? 'ins' : 'del'}`, dataset: { id: String(r.id) } },
        el('button', { type: 'button', className: 'doc-revision-body', title: t('doc.showInText') },
          el('span', { className: 'doc-revision-kind', textContent: t(r.insertion ? 'doc.inserted' : 'doc.deleted') }),
          el('span', { className: 'doc-revision-meta', textContent: [r.author, when && !Number.isNaN(+when)
            ? new Intl.DateTimeFormat(language, { dateStyle: 'medium', timeStyle: 'short' }).format(when) : ''].filter(Boolean).join(' · ') }),
          el('span', { className: 'doc-revision-text', textContent: r.text || '¶' })),
        el('span', { className: 'doc-revision-actions' }, acceptButton, rejectButton));
      item.querySelector('.doc-revision-body')!.addEventListener('click', () => revealRevision(r.id));
      return item;
    }));
    const actions = el('div', { className: 'kit-actions wrap' });
    if (snap.revisions.length) {
      const all = el('button', { type: 'button', className: 'outline-button', textContent: t('doc.acceptAll') });
      all.addEventListener('click', () => attempt(acceptAll));
      const none = el('button', { type: 'button', className: 'outline-button', textContent: t('doc.rejectAll') });
      none.addEventListener('click', () => attempt(rejectAll));
      actions.append(all, none);
    }
    if (snap.trackChanges) {
      const off = el('button', { type: 'button', className: 'outline-button', textContent: t('doc.stopTracking') });
      off.addEventListener('click', () => attempt(stopTracking));
      actions.append(off);
    }
    reviewHost.replaceChildren(section(t('doc.review'), [
      el('p', { className: 'xls-note', textContent: snap.revisions.length
        ? t('doc.changesCount', { count: number(snap.revisions.length) }) : t('doc.trackingOn') }),
      ...(snap.revisions.length ? [el('label', { className: 'xls-check' }, markupCheck, el('span', { textContent: t('doc.showChanges') })), list] : []),
      actions]));
  };
  let contextKey: string | null = null;
  const showContext = () => {
    const where = selectedPicture === null ? tableSelection() : null;
    const key = selectedPicture !== null ? `p${selectedPicture}` : where
      ? `t${where.table.id}:${where.top}:${where.left}:${where.bottom}:${where.right}:${snap.editable}` : '';
    if (key === contextKey) return;
    contextKey = key;
    if (selectedPicture !== null) {
      const picture = pictures.get(selectedPicture);
      if (!picture) return contextHost.replaceChildren();
      const id = picture.id;
      const width = named(numberField({ value: Math.round(picture.width), min: 1, max: 2400, unit: 'px',
        onChange: (v) => send({ command: 'resize_image', id, width_px: Math.round(v) }) }), t('doc.width'));
      const remove = el('button', { type: 'button', className: 'outline-button danger', textContent: t('doc.deletePicture') });
      remove.addEventListener('click', () => attempt(() => removePicture(id)));
      width.querySelector('input')!.disabled = remove.disabled = !snap.editable;
      contextHost.replaceChildren(section(t('slides.pictureLabel'), [row(t('doc.width'), width),
        row(t('doc.height'), el('span', { className: 'doc-readout', textContent: `${Math.round(picture.height)} px` })),
        el('div', { className: 'kit-actions' }, remove)]));
      return;
    }
    if (!where) return contextHost.replaceChildren();
    const buttons = tableItems().filter((item): item is Exclude<MenuItem, { separator: true } | { heading: string }> => 'label' in item).slice(1)
      .map((item) => {
        const b = el('button', { type: 'button', className: 'outline-button', textContent: item.label, disabled: !!item.disabled });
        b.addEventListener('mousedown', (e) => e.preventDefault());
        b.addEventListener('click', () => attempt(() => item.run?.()));
        return b;
      });
    contextHost.replaceChildren(section(t('doc.table'), [
      el('p', { className: 'xls-note', textContent: t('doc.tableSize', { rows: number(where.table.rows.length), columns: number(where.table.rows[0]?.length ?? 0) }) }),
      el('div', { className: 'kit-actions wrap doc-table-actions' }, ...buttons)]));
  };
  const inspector = el('div', { className: 'doc-inspector' }, reviewHost, contextHost, textSection, pageSection);
  const showInspector = () => {
    const toggle = canvas.closest('.editor')?.querySelector<HTMLButtonElement>('.strip-panel-toggle.inspector');
    if (toggle?.getAttribute('aria-pressed') === 'false') toggle.click();
  };
  const reviewButton = el('button', { type: 'button', className: 'text-button', textContent: t('doc.review') });
  reviewButton.addEventListener('click', () => {
    showInspector();
    reveal(reviewHost);
    reviewHost.scrollIntoView({ block: 'nearest' });
  });
  notice.append(reviewButton);

  const updateTools = () => {
    const sel = current();
    const p = blocks.get(sel.start.id);
    rulers.setParagraph(p && snap.editable ? { left: p.leftIndent ?? p.indent, first: p.firstLineIndent ?? 0, right: p.rightIndent ?? 0,
      tabs: (p.tabs ?? []).map((tab) => tab.pos) } : null);
    styleLabelNode.textContent = p && p.level !== null && p.level < 3 ? styleLabel(p.style) : t('format.normal');
    fontLabelNode.textContent = currentFont();
    const size = currentSize();
    sizeLabelNode.textContent = number(size);
    sizeField.set(size);
    const color = currentColor();
    const highlight = currentHighlight();
    colorTool.set(color);
    colorField.set(color);
    highlightTool.set(highlight);
    highlightField.set(highlight);
    boldButton.setAttribute('aria-pressed', String(markState('bold')));
    italicButton.setAttribute('aria-pressed', String(markState('italic')));
    underlineButton.setAttribute('aria-pressed', String(markState('underline')));
    strikeButton.setAttribute('aria-pressed', String(markState('strike')));
    alignButtons.forEach((b, i) => b.setAttribute('aria-pressed', String((p?.align ?? 'left') === alignments[i][0])));
    bulletButton.setAttribute('aria-pressed', String(p?.style === 'bullet_list'));
    numberedButton.setAttribute('aria-pressed', String(p?.style === 'numbered_list'));
    for (const control of editingControls) (control as HTMLButtonElement).disabled = !snap.editable;
    textSection.querySelectorAll<HTMLInputElement | HTMLButtonElement>('input, .kit-well').forEach((c) => (c.disabled = !snap.editable));
  };

  // Edit menu clipboard commands act on the page's selection.
  const restoreFocus = () => {
    surface.focus({ preventScroll: true });
    if (saved) select(saved);
  };
  const clipboardCommand = (command: 'cut' | 'copy') => {
    restoreFocus();
    if (!document.execCommand(command)) notify(t('edit.clipboardDenied', { shortcut: shortcut(command === 'cut' ? 'X' : 'C') }), 'warn');
  };
  const paste = async () => {
    restoreFocus();
    let text: string;
    try {
      text = await navigator.clipboard.readText();
    } catch {
      notify(t('edit.clipboardDenied', { shortcut: shortcut('V') }), 'warn');
      return;
    }
    if (text) await insertText(text, false);
  };
  const insertDate = () => {
    restoreFocus();
    return insertText(new Intl.DateTimeFormat(language, { dateStyle: 'long' }).format(new Date()), false);
  };
  const now = () => blocks.get(current().start.id);
  const save = async (to: string) => {
    const output = await convertSession(session, to);
    if (!output) return;
    if (!(await ctx.save(output, to))) return;
    if (session.edited) {
      await session.markSaved();
      updateSaveState();
    }
  };
  const openPageSetup = () => {
    showInspector();
    reveal(pageSection);
    pageSection.scrollIntoView({ block: 'nearest' });
    paperButton.focus();
  };

  const assistant = editorAssistant('document', session, ctx, () => {
    const { start, end } = current();
    return { selection: { start, end } };
  }, async () => { draw(await session.snapshot<DocSnapshot>()); });
  // The status bar's start (DESIGN.md, "Status bar"): "Page n of m" in the Pages view (the page at the top third of
  // the window, of the page heights the text fills), the word count, and the proofing language (a click picks it:
  // automatic or one of the interface languages; for this window only, not saved with the file).
  const pageStatus = el('span', { className: 'doc-status-text doc-page-status' });
  const views = pagedViews(canvas, kind, () => pageCount?.());
  pageCount = () => {
    pageStatus.hidden = views.current() !== 'pages';
    if (pageStatus.hidden) return;
    const zoomNow = Number(pageWrap.style.zoom || 1);
    const height = (snap.page.heightMm * 96) / 25.4;
    const pages = Math.max(1, Math.ceil(surface.offsetHeight / height - 0.02));
    const top = surface.getBoundingClientRect().top - canvas.getBoundingClientRect().top;
    const at = Math.min(pages, Math.max(1, Math.floor((canvas.clientHeight / 3 - top) / (height * zoomNow)) + 1));
    pageStatus.textContent = t('doc.pageOf', { page: number(at), pages: number(pages) });
  };
  canvas.addEventListener('scroll', () => pageCount?.(), { passive: true });
  new ResizeObserver(() => pageCount?.()).observe(surface);
  const languageName = (code: string) => LANGUAGES.find(([c]) => c === code)?.[1] ?? code;
  let proofing = '';
  const proofingButton = el('button', { type: 'button', className: 'tool with-text doc-proofing', title: t('doc.proofing'),
    aria: { label: t('doc.proofing'), haspopup: 'menu' } });
  const showProofing = () => {
    proofingButton.textContent = proofing ? languageName(proofing) : t('doc.proofingAuto');
    if (proofing) surface.lang = proofing;
    else surface.removeAttribute('lang');
  };
  proofingButton.addEventListener('click', () => showMenu([
    { label: t('doc.proofingAuto'), radio: true, checked: !proofing, run: () => { proofing = ''; showProofing(); } },
    SEP,
    ...LANGUAGES.map(([code, name]): MenuItem => ({ label: name, radio: true, checked: proofing === code, run: () => { proofing = code; showProofing(); } })),
  ], proofingButton, 0, { label: t('doc.proofing') }));
  showProofing();
  const view = el('div', { className: 'doc-view' }, findBar, rulers.element,
    statusBar([pageStatus, statsButton, proofingButton], [views.switcher.element, zoom.button]), pictureInput);
  draw(snap);
  if (snap.selection) select(snap.selection);
  else updateTools();
  return {
    body: view,
    inspector,
    assistant: assistant.element,
    assistantActions: () => [zoom.action(),{
      id:'select_document_range', label:t('edit.selectAll'), value:'JSON {start:{id,offset},end:{id,offset}}, Unicode character offsets', run:value => {
        const {start,end}=JSON.parse(value ?? '{}');
        for(const point of [start,end]) {
          if (!point || !blocks.has(point.id) || !Number.isInteger(point.offset) || point.offset<0 ||
              point.offset > [...(surface.querySelector('[data-para][data-id="'+Number(point.id)+'"]')?.textContent || '')].length)
            throw new Error('Invalid paragraph position.');
        }
        surface.focus(); select({anchor:start,focus:end});
      }}],
    toolbar: [...history.buttons, tool('print', t('menu.print'), ctx.print), 'sep', styleButton, fontButton, sizeButton, 'sep',
      boldButton, italicButton, underlineButton, strikeButton, colorTool, highlightTool, 'sep', ...alignButtons, 'sep', bulletButton, numberedButton,
      'sep', tableButton, pictureButton, signButton, 'sep', findButton, 'sep', statsButton],
    exports: [],
    saveAs: documentSaveAs(kind, (to) => session.run(() => convertSession(session, to, ctx.stem()))),
    shortcut: (e) => views.switcher.key(e),
    fileItems: [{ label: t('doc.pageSetup'), icon: 'file', run: openPageSetup }, { label: t('stats.title'), icon: 'stats', run: stats }],
    menus: [
      { label: t('menu.edit'), items: () => [...history.items(), SEP,
        { label: t('edit.cut'), gesture: true, icon: 'cut', shortcut: shortcut('X'), run: () => clipboardCommand('cut'), disabled: !snap.editable },
        { label: t('edit.copy'), gesture: true, icon: 'copy', shortcut: shortcut('C'), run: () => clipboardCommand('copy') },
        { label: t('edit.paste'), gesture: true, icon: 'paste', shortcut: shortcut('V'), run: paste, disabled: !snap.editable }, SEP,
        { label: t('edit.selectAll'), shortcut: shortcut('A'), run: () => { surface.focus(); document.getSelection()?.selectAllChildren(surface); } }, SEP,
        { label: t('xls.findReplace'), icon: 'search', shortcut: shortcut('F'), run: openFind },
        { label: t('doc.trackedChanges'), submenu: reviewItems }] },
      { label: t('menu.view'), items: () => [...views.switcher.items(), SEP, ...zoom.items(), SEP, ...fullScreenItem()] },
      { label: t('menu.insert'), items: () => [
        { label: t('doc.tableMenu'), icon: 'borderAll', submenu: tableItems },
        { label: t('doc.insertPicture'), icon: 'picture', run: choosePicture, disabled: !snap.editable },
        { label: t('doc.insertSignature'), icon: 'sign', run: () => insertMark('signature'), disabled: !snap.editable },
        { label: t('doc.insertStamp'), icon: 'stamp', run: () => insertMark('stamp'), disabled: !snap.editable }, SEP,
        { label: t('insert.date'), icon: 'calendar', run: insertDate, disabled: !snap.editable },
        { label: t('format.bulletList'), icon: 'bulletList', run: () => toggleList('bullet_list'), disabled: !snap.editable },
        { label: t('format.numberedList'), icon: 'numberedList', run: () => toggleList('numbered_list'), disabled: !snap.editable }] },
      { label: t('menu.format'), items: () => [...styleItems(), SEP,
        { label: t('format.bold'), icon: 'bold', shortcut: shortcut('B'), checked: markState('bold'), run: () => toggleMark('bold') },
        { label: t('format.italic'), icon: 'italic', shortcut: shortcut('I'), checked: markState('italic'), run: () => toggleMark('italic') },
        { label: t('format.underline'), icon: 'underline', shortcut: shortcut('U'), checked: markState('underline'), run: () => toggleMark('underline') },
        { label: t('doc.strike'), icon: 'strike', checked: markState('strike'), run: () => toggleMark('strike') },
        { label: t('doc.fontSize'), submenu: sizeItems }, SEP,
        ...alignments.map(([value, iconName, label]) => ({ label: t(label), icon: iconName, radio: true,
          checked: (now()?.align ?? 'left') === value, run: () => align(value) })), SEP,
        { label: t('format.bulletList'), checked: now()?.style === 'bullet_list', run: () => toggleList('bullet_list') },
        { label: t('format.numberedList'), checked: now()?.style === 'numbered_list', run: () => toggleList('numbered_list') }, SEP,
        { label: t('doc.pageSetup'), icon: 'file', run: openPageSetup }] },
    ],
    keydown: (e) => { shortcuts(e); },
    printable: () => session.run(async () => {
      const host = el('div', { className: 'print-document' });
      const shadow = host.attachShadow({ mode: 'open' });
      const page = snap.page;
      shadow.innerHTML = `<style>@page{size:${page.widthMm}mm ${page.heightMm}mm;margin:${page.marginTopMm}mm ${page.marginRightMm}mm ${page.marginBottomMm}mm ${page.marginLeftMm}mm}.doc{font:12pt/1.5 Arial,"Helvetica Neue","Noto Sans",sans-serif;color:#000;white-space:pre-wrap}p{margin:0 0 6pt}img{max-width:100%;height:auto}table{border-collapse:collapse}td{border:1px solid #bbb;padding:4px 6px;vertical-align:top}a{color:inherit}.doc-del{text-decoration:line-through;color:#b3261e}.doc-ins{text-decoration:underline;color:#1659d6}figure{margin:6pt 0}</style>`;
      const copy = el('div', { className: 'doc' });
      copy.append(...[...surface.childNodes].map((n) => n.cloneNode(true)));
      copy.querySelectorAll('[contenteditable]').forEach((n) => n.removeAttribute('contenteditable'));
      shadow.append(copy);
      return host;
    }),
    download: () => session.run(async () => {
      // Unchanged files download exactly as opened.
      if (!session.edited && !file.blank) return ctx.save(file.bytes, kind);
      await save(kind);
    }),
    settle: () => session.run(async () => {}),
    pendingEdits: () => pendingEdits > 0,
    dirty: () => session.status.dirty,
    edited: () => session.edited,
    undo, redo,
    dispose: () => {
      assistant.dispose();
      clearTimeout(findTimer);
      highlights?.delete('doc-find');
      highlights?.delete('doc-find-current');
      document.removeEventListener('selectionchange', onSelection);
      rulers.dispose();
      images.forEach((source, id) => releaseImage(id, source));
      session.close();
    },
  };
}
