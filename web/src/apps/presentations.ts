// Presentations: the PPT42 editor in the browser. The open deck lives in the engine as a presentation session
// (rust/crates/off42-wasm/src/presentation.rs): every change is a command, one Undo step per user action, and the
// page redraws slides from the SVG the engine draws from the same scene as PPT42's PDF export. The page owns the
// tools around it — slide strip, object handles, in-place text editing, inspector, notes and the slide show.
import { type EditorAction } from '../assistant';
import { el } from '../dom';
import { call, json } from '../engine';
import { FONT_CATEGORIES, type FontPreview, type LibraryFont, fontLibrary, fontPreviews } from '../fonts';
import { t } from '../i18n';
import { icon } from '../icons';
import { chooseMark } from '../shared/marks';
import { type Context, type Editor, type FileApp, createBlank, fullScreenItem, isMod, toggleTool, zoomControl } from '../shell/app';
import { colorButton, colorWell, numberField, pair, row, section, segmented, stepper, thumbRail, ObjectLayer, type Box, type Rail } from '../shell/kit';
import { type MenuItem, SEP, attempt, busy, dropdown, notify, openMenus, showMenu, tool, showAttached } from '../shell/ui';
import { message, rtl, shortcut } from '../shell/util';
import { cssFont, fontPreviewNode, loadDocumentFonts } from './documents';

// MARK: - Engine data

type Align = 'left' | 'center' | 'right';
export type Run = { text: string; family?: string; points?: number; bold?: boolean; italic?: boolean; underline?: boolean; color?: string };
export type Para = { align: Align; bullet: boolean; runs: Run[] };
type TextStyle = { family: string; points: number; bold: boolean; italic: boolean; underline: boolean; color: string; align: Align };
type SlideObject = {
  id: number; kind: string; x: number; y: number; width: number; height: number; rotation: number; group: number | null;
  preset: string | null; fill: string; stroke: string; fillVisible: boolean; strokeVisible: boolean; text: string;
  style: TextStyle; paragraphs: Para[]; cells: string[][]; chart: boolean; canEditText: boolean; canRotate: boolean; original: boolean;
};
type SlideInfo = { id: number; title: string; body: string; notes: string; hidden: boolean; objects: number;
  canEditNotes: boolean; canDelete: boolean; canDuplicate: boolean; canHide: boolean };
type Status = { canUndo: boolean; canRedo: boolean; dirty: boolean };
type Theme = { name: string; background: string; text: string; accent: string; major: string; minor: string };
type DeckState = { slides: SlideInfo[]; current: number; space: { width: number; height: number }; size: { width: number; height: number };
  textScale: number; theme: string | null; themes: Theme[]; format: string | null; canAdd: boolean; status: Status };
type SlideView = { svg: string; media: string[]; notes: string; hidden: boolean; objects?: SlideObject[] };
type Applied = { result: unknown; current: number; status: Status };

export const LAYOUTS = [
  ['title', 'slides.layout.title'], ['title-content', 'slides.layout.titleContent'], ['section', 'slides.layout.section'],
  ['two-content', 'slides.layout.twoContent'], ['title-only', 'slides.layout.titleOnly'], ['blank', 'slides.layout.blank'],
] as const;

/** Insert › Shape: the common presets first (the macOS sections), then every preset by name. */
const SHAPES: [string, string[]][] = [
  ['slides.shapes.basic', ['rect', 'roundRect', 'ellipse', 'triangle', 'rtTriangle', 'diamond', 'parallelogram', 'trapezoid', 'pentagon', 'hexagon', 'octagon', 'donut', 'can', 'cube', 'heart', 'sun', 'moon', 'cloud']],
  ['slides.shapes.arrows', ['rightArrow', 'leftArrow', 'upArrow', 'downArrow', 'leftRightArrow', 'upDownArrow', 'chevron', 'homePlate', 'curvedRightArrow', 'circularArrow']],
  ['slides.shapes.stars', ['star4', 'star5', 'star6', 'star8', 'star12', 'star24', 'ribbon2', 'wave', 'doubleWave']],
  ['slides.shapes.callouts', ['wedgeRectCallout', 'wedgeRoundRectCallout', 'wedgeEllipseCallout', 'cloudCallout', 'borderCallout1']],
  ['slides.shapes.flowchart', ['flowChartProcess', 'flowChartDecision', 'flowChartTerminator', 'flowChartDocument', 'flowChartInputOutput', 'flowChartConnector']],
];

// MARK: - Assistant actions (shared with the chat tests)

export type DraftSlide = { title: string; body: string; notes: string };

export function pageNumber(value: string | undefined, count: number) {
  const n = Number(value);
  if (!Number.isInteger(n) || n < 1 || n > count) throw new Error('Select an existing page from 1 to ' + count);
  return n - 1;
}

export function slideFields(text: string | undefined, base: DraftSlide): DraftSlide {
  const patch = JSON.parse(text ?? '{}');
  if (!patch || typeof patch !== 'object' || Array.isArray(patch) || !Object.keys(patch).length)
    throw new Error('Supply title, body or notes as a JSON object.');
  for (const [key, value] of Object.entries(patch)) {
    if (!Object.hasOwn(base, key) || typeof value !== 'string' || value.length > 32768)
      throw new Error('Invalid slide field: ' + key);
  }
  return { ...base, ...patch };
}

export function slideActions(count: number, select: (index: number) => void, read: () => unknown,
  write: (value: string | undefined, add: boolean) => unknown): EditorAction[] {
  const value = 'JSON with any of {"title":"…","body":"…","notes":"…"}; omitted fields are preserved.';
  return [
    { id: 'select_slide', label: t('menu.slide'), value: 'Slide number, starting at 1', run: v => select(pageNumber(v, count)) },
    { id: 'read_slide', readOnly: true, label: t('menu.slide'), run: read },
    { id: 'edit_slide', label: t('menu.edit'), value, run: v => write(v, false) },
    { id: 'add_slide', label: t('slides.add'), value, disabled: count >= 200, run: v => write(v, true) },
  ];
}

// MARK: - Drawing slides

const mediaUrls = new Map<string, Promise<string>>();

function sniff(bytes: Uint8Array): string {
  if (bytes[0] === 0x89 && bytes[1] === 0x50) return 'image/png';
  if (bytes[0] === 0xff && bytes[1] === 0xd8) return 'image/jpeg';
  if (bytes[0] === 0x47 && bytes[1] === 0x49) return 'image/gif';
  if (bytes[0] === 0x42 && bytes[1] === 0x4d) return 'image/bmp';
  return 'image/webp';
}

/** Parses the engine's slide SVG into a node; its pictures load from the engine once and its fonts from the library. */
function slideNode(deck: number, view: SlideView, fontsRoot?: ParentNode): SVGSVGElement {
  const parsed = new DOMParser().parseFromString(view.svg, 'image/svg+xml');
  const root = parsed.documentElement;
  if (root.nodeName !== 'svg') throw new Error('The slide could not be drawn');
  const svg = document.importNode(root, true) as unknown as SVGSVGElement;
  for (const image of svg.querySelectorAll('image')) {
    const key = image.getAttribute('href')?.replace(/^off42-media:/, '') ?? '';
    const cacheKey = `${deck}:${key}`;
    let url = mediaUrls.get(cacheKey);
    if (!url) {
      url = call<Uint8Array>('deckMedia', deck, key).then((bytes) => URL.createObjectURL(new Blob([bytes as BlobPart], { type: sniff(bytes) })));
      url.catch(() => mediaUrls.delete(cacheKey));
      mediaUrls.set(cacheKey, url);
    }
    image.removeAttribute('href');
    url.then((u) => image.setAttribute('href', u), () => image.setAttribute('opacity', '0'));
  }
  const nodes = svg.querySelectorAll<HTMLElement>('[data-font]');
  nodes.forEach((n) => (n.style.fontFamily = cssFont(n.dataset.font!)));
  const uses = new Map<string, string>();
  nodes.forEach((n) => uses.set(n.dataset.font!, (uses.get(n.dataset.font!) ?? '') + n.textContent));
  if (uses.size) void loadDocumentFonts([...uses].map(([font, text]) => ({ font, text })), fontsRoot ?? svg);
  return svg;
}

/** The slide SVG as a self-contained image (pictures inlined) for canvases and PDF pages. */
async function standaloneSvg(deck: number, view: SlideView): Promise<string> {
  let svg = view.svg;
  for (const key of view.media) {
    const bytes = await call<Uint8Array>('deckMedia', deck, key);
    let binary = '';
    for (let i = 0; i < bytes.length; i += 0x8000) binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
    svg = svg.split(`off42-media:${key}`).join(`data:${sniff(bytes)};base64,${btoa(binary)}`);
  }
  return svg;
}

async function rasterize(svg: string, width: number, height: number): Promise<Uint8Array> {
  // A data: URL, not a blob: one: Chromium taints a canvas that draws a blob-loaded SVG with HTML text in it.
  const image = new Image();
  image.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
  await image.decode();
  const canvas = el('canvas', { width, height });
  const context = canvas.getContext('2d')!;
  context.fillStyle = '#fff';
  context.fillRect(0, 0, width, height);
  context.drawImage(image, 0, 0, width, height);
  const blob = await new Promise<Blob | null>((resolve) => {
    try { canvas.toBlob(resolve, 'image/jpeg', 0.92); } catch { resolve(null); }
  });
  if (!blob) throw new Error(t('slides.pdfFailed'));
  return new Uint8Array(await blob.arrayBuffer());
}

// MARK: - In-place text

const rgbHex = (css: string) => {
  const m = css.match(/\d+(\.\d+)?/g);
  if (!m || m.length < 3) return '#000000';
  return '#' + m.slice(0, 3).map((v) => Math.round(Number(v)).toString(16).padStart(2, '0')).join('');
};

/** The paragraphs of an object, with plain text in the object's style when it has no runs of its own. */
function paragraphsOf(o: SlideObject): Para[] {
  if (o.paragraphs.length) return o.paragraphs;
  const s = o.style;
  return o.text.split('\n').map((line) => ({ align: s.align, bullet: false,
    runs: [{ text: line, family: s.family, points: s.points, bold: s.bold, italic: s.italic, underline: s.underline, color: s.color }] }));
}

/** A contenteditable surface for an object's text: one block per paragraph, one span per run. */
function textEditor(o: SlideObject, px: (points: number) => number): HTMLElement {
  const root = el('div', { className: 'slide-text-editor', contentEditable: 'true', spellcheck: true, role: 'textbox',
    aria: { multiline: 'true', label: t('slides.textBox') } });
  for (const p of paragraphsOf(o)) {
    const block = el('div', { dir: 'auto' });
    block.style.textAlign = p.align === 'left' ? 'start' : p.align === 'right' ? 'end' : 'center';
    if (p.bullet) block.dataset.bullet = '1';
    for (const r of p.runs) {
      if (!r.text) continue;
      const span = el('span', { textContent: r.text });
      const family = r.family ?? o.style.family;
      span.dataset.font = family;
      span.style.fontFamily = cssFont(family);
      span.style.fontSize = `${px(r.points ?? o.style.points)}px`;
      span.style.fontWeight = (r.bold ?? o.style.bold) ? '700' : '400';
      span.style.fontStyle = (r.italic ?? o.style.italic) ? 'italic' : 'normal';
      span.style.textDecorationLine = (r.underline ?? o.style.underline) ? 'underline' : 'none';
      span.style.color = r.color ?? o.style.color;
      block.append(span);
    }
    if (!block.childNodes.length) block.append(el('br'));
    root.append(block);
  }
  root.style.fontFamily = cssFont(o.style.family);
  root.style.fontSize = `${px(o.style.points)}px`;
  root.style.color = o.style.color;
  return root;
}

/** Reads the editor back into paragraphs and runs (sizes from CSS pixels back to points). */
function readEditor(root: HTMLElement, points: (px: number) => number): Para[] {
  const paragraphs: Para[] = [];
  let current: Para | null = null;
  const alignOf = (block: HTMLElement): Align => {
    const a = getComputedStyle(block).textAlign;
    const ltr = getComputedStyle(block).direction !== 'rtl';
    if (a === 'center') return 'center';
    if (a === 'right' || (a === 'end' && ltr) || (a === 'start' && !ltr)) return 'right';
    return 'left';
  };
  const begin = (block: HTMLElement) => {
    current = { align: alignOf(block), bullet: block.dataset.bullet === '1', runs: [] };
    paragraphs.push(current);
  };
  const underlined = (node: HTMLElement) => {
    for (let n: HTMLElement | null = node; n && n !== root.parentElement; n = n.parentElement) {
      if (getComputedStyle(n).textDecorationLine.includes('underline')) return true;
      if (n === root) break;
    }
    return false;
  };
  const visit = (node: Node, block: HTMLElement) => {
    if (node.nodeType === Node.TEXT_NODE) {
      const text = (node.textContent ?? '').replace(/[​\r]/g, '').replace(/\n/g, ' ');
      if (!text) return;
      if (!current) begin(block);
      const parent = node.parentElement!;
      const cs = getComputedStyle(parent);
      const family = (parent.closest<HTMLElement>('[data-font]')?.dataset.font
        ?? cs.fontFamily.split(',')[0].replace(/["']/g, '').trim()) || 'Arial';
      current!.runs.push({ text, family, points: Math.round(points(parseFloat(cs.fontSize)) * 2) / 2,
        bold: Number(cs.fontWeight) >= 600 || cs.fontWeight === 'bold', italic: cs.fontStyle !== 'normal',
        underline: underlined(parent), color: rgbHex(cs.color) });
      return;
    }
    if (!(node instanceof HTMLElement)) return;
    if (node.tagName === 'BR') {
      const parent = node.parentElement;
      if (parent && parent !== root && parent.lastChild === node) { if (!current) begin(block); return; }
      begin(block);
      return;
    }
    if (/^(DIV|P|LI|H\d|BLOCKQUOTE)$/.test(node.tagName)) {
      begin(node);
      node.childNodes.forEach((c) => visit(c, node));
      current = null;
      return;
    }
    node.childNodes.forEach((c) => visit(c, block));
  };
  root.childNodes.forEach((c) => visit(c, root));
  if (!paragraphs.length) paragraphs.push({ align: 'left', bullet: false, runs: [] });
  return paragraphs;
}

// MARK: - Start screen

/**
 * The start screen's theme cards, after the blank card (as on the Mac): one per built-in theme, named after it with
 * "Theme" under it and its title slide drawn by the core. A card opens a new deck in that theme.
 */
/** A built-in theme's name in the interface language (the core and the file keep the English name). */
function themeLabel(name: string): string {
  const key = `slides.themeName.${name}`;
  const text = t(key);
  return text === key ? name : text;
}

export async function setupSlideThemes(app: FileApp) {
  const cards = app.newPane?.querySelector('.new-cards');
  if (!cards) return;
  const probe = await call<number>('deckNew', '');
  let names: string[];
  try {
    names = (await json<DeckState>('deckState', probe)).themes.map((th) => th.name);
  } finally {
    void call('deckClose', probe).catch(() => {});
  }
  cards.querySelectorAll('.theme-card').forEach((c) => c.remove());
  for (const name of names) {
    const art = el('span', { className: 'new-card-slide' });
    const card = el('button', { type: 'button', className: 'new-card theme-card', dataset: { theme: name },
      aria: { label: `${themeLabel(name)}, ${t('home.theme')}` } },
    el('span', { className: 'new-card-art' }, art), el('span', { className: 'new-card-label', textContent: themeLabel(name) }),
    el('span', { className: 'new-card-text', textContent: t('home.theme') }));
    card.addEventListener('click', () => busy(card, () => createBlank(app, { theme: name })));
    cards.append(card);
    void (async () => {
      const id = await call<number>('deckNew', name);
      try {
        // A title slide with the theme's name in its heading font, as the Mac draws its theme previews.
        const applied = await json<{ current: number }>('deckApply', id,
          JSON.stringify({ command: 'add_slide', layout: 'title', title: themeLabel(name), body: t('home.theme') }), null);
        const view = await json<SlideView>('deckSlide', id, applied.current, '{}');
        art.append(slideNode(id, view));
      } finally {
        void call('deckClose', id).catch(() => {});
      }
    })().catch(() => art.append(icon('warn')));
  }
}

// MARK: - The editor

export async function viewPresentation(ctx: Context): Promise<Editor> {
  const kind = ctx.file.blank ? 'pptx' : ctx.kind;
  const id = ctx.file.blank ? await call<number>('deckNew', ctx.file.theme ?? '') : await call<number>('deckOpen', ctx.file.bytes, ctx.kind);
  let deck = await json<DeckState>('deckState', id);
  let disposed = false;
  let edited = false;
  let index = 0;
  let objects: SlideObject[] = [];
  let selection: number[] = [];
  let zoomValue = 0;
  let scale = 1;
  let notesShown = true;
  let editing: { object: SlideObject; root: HTMLElement; range: Range | null; original: string } | null = null;
  let show: SlideShow | null = null;
  let version = 0;
  const views = new Map<number, Promise<SlideView>>();

  // Slide units (the engine's) ↔ points shown on screen.
  const fx = () => deck.size.width / deck.space.width;
  const fy = () => deck.size.height / deck.space.height;
  const toBox = (o: SlideObject): Box => ({ x: o.x * fx(), y: o.y * fy(), w: o.width * fx(), h: o.height * fy(), rotation: o.rotation });

  let chain: Promise<unknown> = Promise.resolve();
  const serial = <T>(task: () => Promise<T>): Promise<T> => {
    const next = chain.then(task, task);
    chain = next.catch(() => undefined);
    return next;
  };

  const slideView = (i: number, objectsToo = false): Promise<SlideView> => {
    if (objectsToo) {
      return json<SlideView>('deckSlide', id, i, JSON.stringify({ objects: true, prompts: { title: t('slides.promptTitle'), text: t('slides.promptText') } }));
    }
    let v = views.get(i);
    if (!v) {
      v = json<SlideView>('deckSlide', id, i, '{}');
      v.catch(() => views.delete(i));
      views.set(i, v);
    }
    return v;
  };

  // MARK: Slide strip
  const rail: Rail = thumbRail({
    count: deck.slides.length, selected: 0, label: t('menu.slide'), aspect: deck.size.width / deck.size.height,
    render: (i, into) => {
      const at = version;
      void slideView(i).then((v) => {
        if (at !== version || disposed) return;
        into.replaceChildren(slideNode(id, v));
        into.parentElement?.classList.toggle('hidden-slide', v.hidden);
      }, () => into.replaceChildren());
    },
    onSelect: (i) => void select(i),
    onMove: (from, to) => void send({ command: 'move_slide', from, to }, true),
    menu: (i, anchor) => {
      void select(i).then(() => showMenu(slideItems(), anchor, 0, { label: t('menu.slide') }));
    },
  });
  const decorateRail = () => rail.querySelectorAll<HTMLElement>('.kit-thumb').forEach((item, i) => {
    item.classList.add('thumb');
    item.classList.toggle('hidden-slide', !!deck.slides[i]?.hidden);
    item.title = deck.slides[i]?.hidden ? t('slides.hidden') : deck.slides[i]?.title ?? '';
  });
  decorateRail();

  // MARK: Stage
  const svgHost = el('div', { className: 'slide-svg-host' });
  const editorHost = el('div', { className: 'slide-editor-host' });
  const layer = new ObjectLayer({
    width: deck.size.width, height: deck.size.height, scale: () => scale, nudge: 1,
    onSelect: (ids) => {
      if (editing && !ids.includes(String(editing.object.id))) void finishEdit();
      selection = ids.map(Number);
      updateInspector();
      updateTools();
    },
    onChange: (changes, phase) => {
      if (phase === 'preview') {
        for (const c of changes) preview(Number(c.id), c.box);
        return;
      }
      const list = changes.map((c) => {
        const o = objects.find((x) => x.id === Number(c.id))!;
        const change: Record<string, number> = { id: o.id, x: c.box.x / fx(), y: c.box.y / fy(), width: c.box.w / fx(), height: c.box.h / fy() };
        if ((c.box.rotation ?? 0) !== o.rotation) change.rotation = c.box.rotation ?? 0;
        return change;
      });
      void send({ command: 'update', slide: index, objects: list }).catch(() => redraw());
    },
    onDelete: (ids) => void removeObjects(ids.map(Number)),
    onOpen: (oid) => void open(Number(oid)),
    onBackground: () => { if (editing) void finishEdit(); return false; },
  });
  const surface = el('div', { className: 'slide-surface' }, svgHost, layer.element, editorHost);
  const stage = el('div', { className: 'slide-stage' }, surface);
  const position = el('span', { className: 'slide-position' });
  const notes = el('textarea', { className: 'notes-text', dir: 'auto', placeholder: t('slides.notesPlaceholder'),
    aria: { label: t('slides.notesTitle') }, maxLength: 32768 });
  const notesPane = el('div', { className: 'slide-notes' }, notes);
  let notesTimer: ReturnType<typeof setTimeout> | undefined;
  const commitNotes = () => {
    clearTimeout(notesTimer);
    const slide = deck.slides[index];
    if (!slide || notes.value === slide.notes) return Promise.resolve();
    const at = index;
    slide.notes = notes.value;
    return send({ command: 'set_notes', slide: at, notes: notes.value }).catch((e) => { notify(message(e), 'warn'); });
  };
  notes.addEventListener('input', () => { clearTimeout(notesTimer); notesTimer = setTimeout(() => void commitNotes(), 1200); });
  notes.addEventListener('blur', () => void commitNotes());

  const layout = () => {
    const pad = 48;
    scale = zoomValue === 0
      ? Math.max(0.1, Math.min((stage.clientWidth - pad) / deck.size.width, (stage.clientHeight - pad) / deck.size.height))
      : zoomValue / 100;
    surface.style.width = `${deck.size.width * scale}px`;
    surface.style.height = `${deck.size.height * scale}px`;
    layer.layout();
    if (editing) placeEditor();
  };
  const observer = new ResizeObserver(() => layout());
  observer.observe(stage);

  /** Moves an object's drawing while it is dragged (the engine redraws it at the end of the gesture). */
  const preview = (oid: number, box: Box) => {
    const o = objects.find((x) => x.id === oid);
    const g = svgHost.querySelector<SVGGElement>(`g[data-object="${oid}"]`);
    if (!o || !g) return;
    const ocx = o.x + o.width / 2, ocy = o.y + o.height / 2;
    const ncx = (box.x + box.w / 2) / fx(), ncy = (box.y + box.h / 2) / fy();
    const sx = box.w / fx() / o.width, sy = box.h / fy() / o.height;
    g.setAttribute('transform', `translate(${ncx} ${ncy}) rotate(${box.rotation ?? 0}) scale(${sx} ${sy}) rotate(${-o.rotation}) translate(${-ocx} ${-ocy})`);
  };

  const redraw = async () => {
    const at = index;
    const v = await slideView(at, true);
    if (disposed || at !== index) return;
    objects = v.objects ?? [];
    svgHost.replaceChildren(slideNode(id, v, svgHost));
    layer.setSize(deck.size.width, deck.size.height);
    layer.setItems(objects.map((o) => ({ id: String(o.id), ...toBox(o), keepRatio: o.kind === 'Picture', label: kindLabel(o) })));
    selection = layer.selection().map(Number);
    if (document.activeElement !== notes) notes.value = deck.slides[at]?.notes ?? '';
    notes.readOnly = !deck.slides[at]?.canEditNotes;
    position.textContent = t('slides.position', { index: at + 1, count: deck.slides.length })
      + (deck.slides[at]?.hidden ? ` · ${t('slides.hidden')}` : '');
    stage.classList.toggle('hidden-slide', !!deck.slides[at]?.hidden);
    layout();
    updateInspector();
    updateTools();
    ctx.changed();
  };

  const select = async (i: number) => {
    i = Math.max(0, Math.min(deck.slides.length - 1, i));
    if (editing) await finishEdit();
    if (i !== index) await commitNotes();
    if (i !== index) layer.select([], false);
    index = i;
    rail.select(i);
    await redraw();
  };

  /** Sends a request to the engine (one Undo step) and redraws; `deckWide` redraws every thumbnail. */
  const send = (request: unknown, deckWide = false, media?: Uint8Array): Promise<unknown> => serial(async () => {
    const applied = await json<Applied>('deckApply', id, JSON.stringify(request), media ?? null);
    edited = true;
    await reload(applied.current, deckWide);
    return applied.result;
  });

  const reload = async (current: number, deckWide: boolean) => {
    const before = deck.slides.length;
    deck = await json<DeckState>('deckState', id);
    if (disposed) return;
    if (deckWide || before !== deck.slides.length) {
      version++;
      views.clear();
      rail.refresh(deck.slides.length);
    } else {
      views.delete(current);
      views.delete(index);
      rail.redraw(current);
      if (current !== index) rail.redraw(index);
    }
    decorateRail();
    if (current !== index) layer.select([], false);
    index = Math.max(0, Math.min(deck.slides.length - 1, current));
    rail.select(index);
    await redraw();
  };

  const history = (undo: boolean) => serial(async () => {
    if (editing) {
      // Undo while typing undoes typing; the engine's Undo starts after the text is committed.
      document.execCommand(undo ? 'undo' : 'redo');
      return;
    }
    await commitNotesNow();
    const result = await json<{ changed: boolean; current: number }>(undo ? 'deckUndo' : 'deckRedo', id);
    if (result.changed) await reload(result.current, true);
  });
  const commitNotesNow = async () => {
    clearTimeout(notesTimer);
    const slide = deck.slides[index];
    if (slide && notes.value !== slide.notes) {
      slide.notes = notes.value;
      const applied = await json<Applied>('deckApply', id, JSON.stringify({ command: 'set_notes', slide: index, notes: notes.value }), null);
      edited = true;
      await reload(applied.current, false);
    }
  };

  // MARK: Objects
  const kindLabel = (o: SlideObject) => ({ Text: t('slides.textBox'), Picture: t('slides.pictureLabel'), Table: t('slides.table'),
    Chart: t('slides.chart'), Line: t('slides.line') } as Record<string, string>)[o.kind] ?? t('slides.shape');
  const selected = () => objects.filter((o) => selection.includes(o.id));
  const texty = (o: SlideObject) => ['Text', 'Rectangle', 'Ellipse'].includes(o.kind);

  const removeObjects = async (ids: number[]) => {
    if (!ids.length) return;
    if (editing) await finishEdit();
    await send({ command: 'delete_objects', slide: index, objects: ids });
    layer.select([]);
  };

  const insert = async (command: Record<string, unknown>, media?: Uint8Array) => {
    if (editing) await finishEdit();
    const result = await send({ command: 'insert', slide: index, ...command }, false, media) as { object: number };
    layer.select([String(result.object)]);
    layer.element.focus({ preventScroll: true });
    return result.object;
  };
  const insertText = async () => {
    const oid = await insert({ kind: 'text' });
    await open(oid);
  };
  const insertPicture = (bytes: Uint8Array, width: number, height: number) => {
    // Fit within 60 % of the slide, keeping proportions on screen (points), then convert to slide units.
    const k = Math.min(1, (deck.size.width * 0.6) / width, (deck.size.height * 0.6) / height);
    return insert({ kind: 'picture', width: (width * k) / fx(), height: (height * k) / fy() }, bytes);
  };
  const pictureInput = el('input', { type: 'file', accept: 'image/png,image/jpeg,image/gif,image/webp,image/bmp', hidden: true });
  pictureInput.addEventListener('change', () => attempt(async () => {
    const file = pictureInput.files?.[0];
    pictureInput.value = '';
    if (!file) return;
    const bytes = new Uint8Array(await file.arrayBuffer());
    const bitmap = await createImageBitmap(new Blob([bytes as BlobPart]));
    const size = [bitmap.width * 0.75, bitmap.height * 0.75];
    bitmap.close();
    await insertPicture(bytes, size[0], size[1]);
  }));
  const insertMark = async () => {
    const mark = await chooseMark();
    if (!mark) return;
    const pt = (mm: number) => (mm * 72) / 25.4;
    await insertPicture(mark.png, pt(mark.widthMm), pt(mark.heightMm));
  };
  const insertTable = () => {
    const rows = numberField({ value: 3, min: 1, max: 100, label: t('slides.rows'), onChange: () => {} });
    const columns = numberField({ value: 3, min: 1, max: 100, label: t('slides.columns'), onChange: () => {} });
    const ok = el('button', { type: 'submit', className: 'pill-button', textContent: t('marks.insert') });
    const cancel = el('button', { type: 'button', className: 'tool with-text', textContent: t('common.cancel') });
    const form = el('form', { className: 'slide-dialog-form' }, el('h2', { textContent: t('slides.insertTable') }),
      pair(rows, columns), el('div', { className: 'dialog-actions' }, cancel, ok));
    const dialog = el('dialog', { className: 'slide-dialog', aria: { label: t('slides.insertTable') } }, form);
    dialog.addEventListener('close', () => dialog.remove());
    cancel.onclick = () => dialog.close();
    form.onsubmit = (e) => {
      e.preventDefault();
      rows.querySelector('input')!.dispatchEvent(new Event('change'));
      columns.querySelector('input')!.dispatchEvent(new Event('change'));
      dialog.close();
      void attempt(() => insert({ kind: 'table', rows: rows.value(), columns: columns.value() }));
    };
    document.body.append(dialog);
    showAttached(dialog);
  };

  /** Edits a table's cells in a grid; rows and columns can be added and removed there (each its own Undo step). */
  const editTable = (o: SlideObject) => {
    let cells = o.cells.map((r) => [...r]);
    const grid = el('div', { className: 'slide-table-grid' });
    const draw = () => {
      grid.style.gridTemplateColumns = `repeat(${cells[0]?.length ?? 1}, minmax(80px, 1fr))`;
      grid.replaceChildren(...cells.flatMap((r, ri) => r.map((value, ci) => {
        const input = el('input', { value, dir: 'auto', aria: { label: `${ri + 1}:${ci + 1}` } });
        input.addEventListener('input', () => (cells[ri][ci] = input.value));
        return input;
      })));
    };
    const structure = (action: string, at: number) => attempt(async () => {
      await send({ command: 'set_cells', slide: index, object: o.id, cells });
      await send({ command: 'table', slide: index, object: o.id, action, index: at });
      cells = objects.find((x) => x.id === o.id)?.cells.map((r) => [...r]) ?? cells;
      draw();
    });
    const tools = el('div', { className: 'slide-table-tools' },
      tool('insertRow', t('slides.addRow'), () => structure('addRow', cells.length)),
      tool('deleteRow', t('slides.deleteRow'), () => structure('deleteRow', cells.length - 1)),
      tool('insertColumn', t('slides.addColumn'), () => structure('addColumn', cells[0].length)),
      tool('deleteColumn', t('slides.deleteColumn'), () => structure('deleteColumn', cells[0].length - 1)));
    if (o.original) tools.hidden = true;
    const ok = el('button', { type: 'submit', className: 'pill-button', textContent: t('common.done') });
    const cancel = el('button', { type: 'button', className: 'tool with-text', textContent: t('common.cancel') });
    const form = el('form', { className: 'slide-dialog-form wide' }, el('h2', { textContent: t('slides.editTable') }), tools, grid,
      el('div', { className: 'dialog-actions' }, cancel, ok));
    const dialog = el('dialog', { className: 'slide-dialog', aria: { label: t('slides.editTable') } }, form);
    dialog.addEventListener('close', () => dialog.remove());
    cancel.onclick = () => dialog.close();
    form.onsubmit = (e) => {
      e.preventDefault();
      dialog.close();
      void attempt(() => send({ command: 'set_cells', slide: index, object: o.id, cells }));
    };
    draw();
    document.body.append(dialog);
    showAttached(dialog);
    (grid.firstElementChild as HTMLElement | null)?.focus();
  };

  /** Double click or Enter: text in place, table cells in a grid. */
  const open = async (oid: number) => {
    const o = objects.find((x) => x.id === oid);
    if (!o) return;
    if (o.kind === 'Table') return editTable(o);
    if (!texty(o)) return;
    if (!o.canEditText) { notify(t('slides.textLocked'), 'warn'); return; }
    if (editing?.object.id === oid) return;
    if (editing) await finishEdit();
    const px = (points: number) => (points / deck.textScale) * fy() * scale;
    const root = textEditor(o, px);
    editing = { object: o, root, range: null, original: JSON.stringify(readEditorSafe(root)) };
    editorHost.replaceChildren(root);
    placeEditor();
    svgHost.querySelector(`g[data-object="${oid}"]`)?.classList.add('editing');
    layer.element.classList.add('text-editing');
    root.focus();
    const range = document.createRange();
    range.selectNodeContents(root);
    if (o.text) range.collapse(false);
    const sel = getSelection();
    sel?.removeAllRanges();
    sel?.addRange(range);
    editing.original = JSON.stringify(readEditorSafe(root));
    root.addEventListener('keydown', (e) => {
      if (e.key === 'Escape') { e.preventDefault(); void finishEdit(); layer.element.focus(); }
      else if (isMod(e) && ['b', 'i', 'u'].includes(e.key.toLowerCase())) {
        e.preventDefault();
        inline({ b: { bold: true }, i: { italic: true }, u: { underline: true } }[e.key.toLowerCase() as 'b' | 'i' | 'u']);
      }
      e.stopPropagation();
    });
    root.addEventListener('paste', (e) => {
      e.preventDefault();
      document.execCommand('insertText', false, e.clipboardData?.getData('text/plain') ?? '');
    });
    root.addEventListener('focusout', (e) => {
      const to = e.relatedTarget as HTMLElement | null;
      if (to && (to.closest('.toolbar, .workspace-inspector, .menu, [role="menubar"], dialog') || root.contains(to))) return;
      setTimeout(() => { if (editing?.root === root && !root.contains(document.activeElement)
        && !document.activeElement?.closest('.toolbar, .workspace-inspector, .menu, dialog')) void finishEdit(); }, 0);
    });
    updateInspector();
    updateTools();
  };
  const readEditorSafe = (root: HTMLElement) => {
    const points = (cssPx: number) => (cssPx / (fy() * scale)) * deck.textScale;
    return root.isConnected ? readEditor(root, points) : [];
  };
  const placeEditor = () => {
    if (!editing) return;
    const o = editing.object;
    const box = toBox(o);
    const r = editing.root;
    const inset = 5 * fx() * scale;
    r.style.left = `${box.x * scale}px`;
    r.style.top = `${box.y * scale}px`;
    r.style.width = `${box.w * scale}px`;
    r.style.minHeight = `${box.h * scale}px`;
    r.style.padding = `${inset}px`;
    r.style.transform = o.rotation ? `rotate(${o.rotation}deg)` : '';
  };
  document.addEventListener('selectionchange', () => {
    const sel = getSelection();
    if (editing && sel?.rangeCount && editing.root.contains(sel.anchorNode)) editing.range = sel.getRangeAt(0).cloneRange();
  });
  const finishEdit = async () => {
    const current = editing;
    if (!current) return;
    const paragraphs = readEditorSafe(current.root);
    editing = null;
    layer.element.classList.remove('text-editing');
    const changed = JSON.stringify(paragraphs) !== current.original;
    try {
      if (changed) {
        await send({ command: 'set_text', slide: index, object: current.object.id,
          paragraphs: paragraphs.map((p) => ({ align: p.align, bullet: p.bullet, runs: p.runs })) });
      }
    } catch (error) {
      notify(message(error), 'warn');
    } finally {
      editorHost.replaceChildren();
      svgHost.querySelector('g.editing')?.classList.remove('editing');
      if (!changed) { updateInspector(); updateTools(); }
    }
  };

  /** Character formatting of the selected text while editing in place. */
  const restoreRange = () => {
    if (!editing) return;
    editing.root.focus({ preventScroll: true });
    if (editing.range) {
      const sel = getSelection();
      sel?.removeAllRanges();
      sel?.addRange(editing.range);
    }
  };
  const blocksInRange = (): HTMLElement[] => {
    if (!editing) return [];
    const blocks = [...editing.root.children] as HTMLElement[];
    const range = editing.range;
    if (!range) return blocks;
    const hit = blocks.filter((b) => range.intersectsNode(b));
    return hit.length ? hit : blocks;
  };
  const inline = (patch: Partial<Run> & { align?: Align; bullet?: boolean }) => {
    if (!editing) return;
    restoreRange();
    document.execCommand('styleWithCSS', false, 'true');
    if (patch.bold !== undefined) document.execCommand('bold');
    if (patch.italic !== undefined) document.execCommand('italic');
    if (patch.underline !== undefined) document.execCommand('underline');
    if (patch.color) document.execCommand('foreColor', false, patch.color);
    if (patch.family) {
      document.execCommand('fontName', false, patch.family);
      editing.root.querySelectorAll<HTMLElement>('[style*="font-family"]').forEach((n) => {
        const family = n.style.fontFamily.split(',')[0].replace(/["']/g, '').trim();
        if (family === patch.family) { n.dataset.font = family; n.style.fontFamily = cssFont(family); }
      });
      void loadDocumentFonts([{ font: patch.family, text: editing.root.textContent ?? '' }], editing.root);
    }
    if (patch.points) {
      document.execCommand('styleWithCSS', false, 'false');
      document.execCommand('fontSize', false, '7');
      const px = (patch.points / deck.textScale) * fy() * scale;
      editing.root.querySelectorAll('font[size="7"]').forEach((f) => {
        const span = el('span');
        span.style.fontSize = `${px}px`;
        span.append(...f.childNodes);
        f.replaceWith(span);
      });
      document.execCommand('styleWithCSS', false, 'true');
    }
    if (patch.align) for (const b of blocksInRange()) b.style.textAlign = patch.align === 'left' ? 'start' : patch.align === 'right' ? 'end' : 'center';
    if (patch.bullet !== undefined) for (const b of blocksInRange()) { if (patch.bullet) b.dataset.bullet = '1'; else delete b.dataset.bullet; }
    const sel = getSelection();
    if (sel?.rangeCount && editing.root.contains(sel.anchorNode)) editing.range = sel.getRangeAt(0).cloneRange();
    updateTools();
  };

  /** Formatting from the strip and inspector: the selected text while editing, otherwise whole objects. */
  const formatText = (patch: { bold?: boolean; italic?: boolean; underline?: boolean; points?: number; family?: string;
    color?: string; align?: Align; bullet?: boolean }) => attempt(async () => {
    if (editing) return inline(patch);
    const ids = selected().filter(texty).map((o) => o.id);
    if (!ids.length) return;
    if (patch.family) void loadDocumentFonts([{ font: patch.family, text: selected().map((o) => o.text).join('\n') }], svgHost);
    await send({ command: 'format', slide: index, objects: ids, ...patch });
  });
  const firstText = () => selected().find(texty);
  const textState = () => {
    const o = editing?.object ?? firstText();
    if (!o) return null;
    const p = o.paragraphs[0];
    const r = p?.runs[0];
    return {
      bold: editing ? document.queryCommandState('bold') : (r?.bold ?? o.style.bold),
      italic: editing ? document.queryCommandState('italic') : (r?.italic ?? o.style.italic),
      underline: editing ? document.queryCommandState('underline') : (r?.underline ?? o.style.underline),
      points: r?.points ?? o.style.points, family: r?.family ?? o.style.family, color: r?.color ?? o.style.color,
      align: p?.align ?? o.style.align, bullet: !!p?.bullet,
    };
  };

  // MARK: Slides
  const addSlide = (layoutName: string) => attempt(async () => {
    if (editing) await finishEdit();
    await commitNotesNow();
    await send({ command: 'add_slide', after: index, layout: layoutName }, true);
  });
  const slideCommand = (command: string, extra: Record<string, unknown> = {}) => attempt(async () => {
    if (editing) await finishEdit();
    await commitNotesNow();
    await send({ command, slide: index, ...extra }, true);
  });
  const layoutItems = (): MenuItem[] => LAYOUTS.map(([name, label]) => ({ label: t(label), disabled: !deck.canAdd, run: () => addSlide(name) }));
  const slideItems = (): MenuItem[] => {
    const s = deck.slides[index];
    return [
      { label: t('slides.newSlide'), icon: 'plus', submenu: layoutItems, disabled: !deck.canAdd },
      { label: t('slides.duplicate'), icon: 'copy', run: () => slideCommand('duplicate_slide'), disabled: !s?.canDuplicate },
      { label: t('slides.delete'), icon: 'close', run: () => slideCommand('delete_slide'), disabled: !s?.canDelete },
      { label: t('slides.hide'), checked: !!s?.hidden, run: () => slideCommand('set_hidden', { hidden: !s?.hidden }), disabled: !s?.canHide },
    ];
  };
  const themeItems = (): MenuItem[] => [
    { label: t('slides.noTheme'), radio: true, checked: !deck.theme, run: () => setTheme(null) },
    ...deck.themes.map((th) => ({ label: themeLabel(th.name), radio: true, checked: deck.theme === th.name, run: () => setTheme(th.name) })),
  ];
  const setTheme = (name: string | null) => attempt(async () => {
    if (editing) await finishEdit();
    await send({ command: 'set_theme', name }, true);
  });
  const arrange = (to: string) => attempt(async () => {
    const ids = selected().map((o) => o.id);
    if (ids.length) await send({ command: 'arrange', slide: index, objects: ids, to });
  });
  const align = (mode: string) => attempt(async () => {
    const ids = selected().map((o) => o.id);
    if (ids.length > 1) await send({ command: 'align', slide: index, objects: ids, mode });
  });
  const duplicateObjects = () => attempt(async () => {
    const ids = selected().map((o) => o.id);
    if (!ids.length) return;
    const result = await send({ command: 'duplicate_objects', slide: index, objects: ids }) as { objects: number[] };
    layer.select(result.objects.map(String));
  });

  // MARK: Tool strip
  const undoButton = tool('undo', `${t('edit.undo')} (${shortcut('Z')})`, () => attempt(() => history(true)));
  const redoButton = tool('redo', `${t('edit.redo')} (${shortcut('⇧Z')})`, () => attempt(() => history(false)));
  // Slide ▾ (DESIGN.md, PPT42 window): a popover of the layouts as thumbnails in the theme's colours.
  const newSlideButton = el('button', { type: 'button', className: 'tool bar-tool with-text new-slide-button', title: t('slides.newSlide'),
    aria: { label: t('slides.add'), haspopup: 'dialog', expanded: 'false' } },
    icon('slideAdd'), el('span', { textContent: t('menu.slide') }), icon('down', 'icon small'));
  const layoutPopover = el('dialog', { className: 'slide-layout-popover', aria: { label: t('slides.newSlide') } });
  layoutPopover.addEventListener('close', () => newSlideButton.setAttribute('aria-expanded', 'false'));
  const layoutPicker = () => {
    const th = deck.themes.find((x) => x.name === deck.theme);
    const grid = el('div', { className: 'slide-layout-grid', role: 'list' }, ...LAYOUTS.map(([name, label]) => {
      const art = el('span', { className: `slide-layout-art layout-${name}` }, el('i', { className: 'a' }), el('i', { className: 'b' }), el('i', { className: 'c' }));
      art.style.background = th?.background ?? '#ffffff';
      art.style.color = th?.text ?? '#1f1f1f';
      art.style.setProperty('--layout-accent', th?.accent ?? '#9aa0a6');
      const b = el('button', { type: 'button', className: 'slide-layout-choice', role: 'listitem', dataset: { layout: name }, disabled: !deck.canAdd },
        art, el('span', { textContent: t(label) }));
      b.addEventListener('click', () => { layoutPopover.close(); void addSlide(name); });
      return b;
    }));
    layoutPopover.replaceChildren(el('h3', { className: 'popover-title', textContent: t('slides.newSlide') }), grid);
  };
  newSlideButton.addEventListener('click', () => {
    if (layoutPopover.open) { layoutPopover.close(); return; }
    layoutPicker();
    showAttached(layoutPopover, newSlideButton);
    newSlideButton.setAttribute('aria-expanded', 'true');
    layoutPopover.querySelector<HTMLButtonElement>('.slide-layout-choice:not(:disabled)')?.focus();
  });
  const textButton = tool('text', t('slides.textBox'), () => attempt(insertText));
  const shapeButton = tool('ellipse', t('slides.shape'), () => {});
  let shapeNames: string[] | null = null;
  const shapeItems = (): MenuItem[] => [
    { label: t('slides.shapes.line'), run: () => attempt(() => insert({ kind: 'line' })) },
    SEP,
    ...SHAPES.map(([label, names]): MenuItem => ({ label: t(label), submenu: () => names.map((name) => ({ label: name, run: () => attempt(() => insert({ kind: 'shape', preset: name })) })) })),
    { label: t('slides.shapes.all'), submenu: () => (shapeNames ?? []).map((name) => ({ label: name, run: () => attempt(() => insert({ kind: 'shape', preset: name })) })) },
  ];
  void json<string[]>('deckShapes').then((names) => (shapeNames = names));
  dropdown(shapeButton, shapeItems, { label: t('slides.shape') });
  const pictureButton = tool('picture', t('slides.picture'), () => pictureInput.click());
  const tableButton = tool('insertRow', t('slides.insertTable'), insertTable);
  const markButton = tool('signatures', t('marks.title'), () => attempt(insertMark));
  const boldButton = toggleTool('bold', `${t('format.bold')} (${shortcut('B')})`, () => formatText({ bold: !textState()?.bold }));
  const italicButton = toggleTool('italic', `${t('format.italic')} (${shortcut('I')})`, () => formatText({ italic: !textState()?.italic }));
  const underlineButton = toggleTool('underline', `${t('format.underline')} (${shortcut('U')})`, () => formatText({ underline: !textState()?.underline }));
  const textColor = colorButton({ icon: 'text', label: t('slides.textColor'), value: '#000000', onChange: (v) => v && formatText({ color: v }) });
  textColor.addEventListener('mousedown', (e) => e.preventDefault());
  const alignButtons = (['left', 'center', 'right'] as const).map((a) =>
    toggleTool(a === 'left' ? 'alignLeft' : a === 'center' ? 'alignCenter' : 'alignRight',
      t(a === 'left' ? 'format.alignLeft' : a === 'center' ? 'format.alignCenter' : 'format.alignRight'), () => formatText({ align: a })));
  const bulletButton = toggleTool('bulletList', t('format.bulletList'), () => formatText({ bullet: !textState()?.bullet }));
  const zoom = zoomControl([50, 75, 100, 150, 200], 0, (z) => {
    zoomValue = z;
    stage.classList.toggle('zoomed', z !== 0);
    layout();
  }, true);
  const toggleNotes = () => {
    notesShown = !notesShown;
    notesPane.hidden = !notesShown;
    notesButton.setAttribute('aria-pressed', String(notesShown));
    layout();
  };
  const notesButton = tool('notes', t('slides.notesTitle'), toggleNotes);
  notesButton.setAttribute('aria-pressed', 'true');
  // The accent ▶ Play ▾ at the right of the toolbar row: plays from the current slide; its menu from the beginning or
  // with the presenter view.
  const playMain = el('button', { type: 'button', className: 'play-main', title: t('slides.playHere'), aria: { label: t('slides.play') } },
    icon('play'), el('span', { textContent: t('slides.show') }));
  playMain.addEventListener('click', () => void play(false));
  const playMore = el('button', { type: 'button', className: 'play-more', title: t('slides.play'), aria: { label: `${t('slides.play')} ▾` } },
    icon('down', 'icon small'));
  dropdown(playMore, () => [
    { label: t('slides.play'), icon: 'play', gesture: true, run: () => play(false) },
    { label: t('slides.playFromStart'), gesture: true, run: () => play(false, 0) },
    { label: t('slides.presenter'), gesture: true, run: () => play(true) },
    { label: t('slides.rehearse'), run: () => play(true, index, { rehearse: true }) },
    SEP,
    { label: t('slides.inWindow'), run: () => play(false, index, { window: true }) },
  ], { alignEnd: true, label: t('slides.play') });
  const playButton = el('div', { className: 'play-split', role: 'group', aria: { label: t('slides.play') } }, playMain, playMore);
  const prevButton = tool(rtl() ? 'next' : 'prev', t('menu.previousSlide'), () => void select(index - 1));
  const nextButton = tool(rtl() ? 'prev' : 'next', t('menu.nextSlide'), () => void select(index + 1));

  const updateTools = () => {
    undoButton.disabled = !deck.status.canUndo && !editing;
    redoButton.disabled = !deck.status.canRedo && !editing;
    newSlideButton.disabled = !deck.canAdd;
    const state = textState();
    for (const b of [boldButton, italicButton, underlineButton, textColor, bulletButton, ...alignButtons]) b.disabled = !state;
    boldButton.setAttribute('aria-pressed', String(!!state?.bold));
    italicButton.setAttribute('aria-pressed', String(!!state?.italic));
    underlineButton.setAttribute('aria-pressed', String(!!state?.underline));
    bulletButton.setAttribute('aria-pressed', String(!!state?.bullet));
    alignButtons.forEach((b, i) => b.setAttribute('aria-pressed', String(state?.align === ['left', 'center', 'right'][i])));
    if (state) textColor.set(state.color);
    prevButton.disabled = index === 0;
    nextButton.disabled = index >= deck.slides.length - 1;
  };

  // MARK: Fonts
  let fontMenu: { library: LibraryFont[]; previews: Record<string, FontPreview> } | null = null;
  const fontButtonLabel = el('span', { className: 'style-label', textContent: 'Arial' });
  const fontButton = el('button', { type: 'button', className: 'tool with-text style-button font-button', title: t('format.font'),
    aria: { label: t('format.font') } }, fontButtonLabel, icon('down', 'icon small'));
  fontButton.addEventListener('mousedown', (e) => e.preventDefault());
  const fontItems = (): MenuItem[] => {
    const now = textState()?.family ?? '';
    const used = [...new Set([now, ...objects.flatMap((o) => [o.style.family, ...o.paragraphs.flatMap((p) => p.runs.map((r) => r.family ?? ''))])].filter(Boolean))].sort();
    const items: MenuItem[] = [{ heading: t('format.fontsInDocument') }];
    for (const family of used) items.push({ label: family, checked: family === now, radio: true, run: () => formatText({ family }) });
    if (!fontMenu) return [...items, SEP, { label: t('format.fontsLoading'), disabled: true }];
    for (const category of FONT_CATEGORIES) {
      const fonts = fontMenu.library.filter((f) => f.category === category);
      if (!fonts.length) continue;
      items.push(SEP, { heading: t(`format.fontCategory.${category}`) });
      for (const font of fonts) {
        const preview = fontMenu.previews[font.id];
        items.push({ label: font.name, checked: font.name === now, radio: true, run: () => formatText({ family: font.name }),
          hint: font.metric[0] ? `≈ ${font.metric[0]}` : undefined,
          preview: preview ? () => fontPreviewNode(preview, font.name) : undefined });
      }
    }
    return items;
  };
  fontButton.addEventListener('click', () => {
    if (fontMenu) return;
    void Promise.all([fontLibrary(), fontPreviews()]).then(([library, previews]) => {
      fontMenu = { library: library.fonts, previews };
      if (openMenus[0]?.anchor === fontButton) showMenu(fontItems(), fontButton, 0, { focus: 'first', label: t('format.font') });
    }, (error) => notify(message(error), 'warn'));
  }, true);
  dropdown(fontButton, fontItems, { label: t('format.font') });

  // MARK: Inspector
  const inspector = el('div', { className: 'slides-inspector' });
  const updateInspector = () => {
    const list = selected();
    const sections: HTMLElement[] = [];
    if (!list.length && !editing) {
      const s = deck.slides[index];
      const themes = el('div', { className: 'slide-themes', role: 'radiogroup', aria: { label: t('slides.theme') } },
        ...[null, ...deck.themes].map((th) => {
          const b = el('button', { type: 'button', role: 'radio', className: 'slide-theme', title: th ? themeLabel(th.name) : t('slides.noTheme'),
            aria: { label: th ? themeLabel(th.name) : t('slides.noTheme'), checked: String((deck.theme ?? null) === (th?.name ?? null)) } },
            el('span', { className: 'slide-theme-swatch' }, el('b', { textContent: 'Aa' })), el('span', { textContent: th ? themeLabel(th.name) : t('slides.noTheme') }));
          const sw = b.firstElementChild as HTMLElement;
          sw.style.background = th?.background ?? '#ffffff';
          sw.style.color = th?.text ?? '#000000';
          sw.style.borderBottomColor = th?.accent ?? '#c7ccd4';
          b.addEventListener('click', () => setTheme(th?.name ?? null));
          return b;
        }));
      const hidden = el('input', { type: 'checkbox', checked: !!s?.hidden, disabled: !s?.canHide });
      hidden.addEventListener('change', () => slideCommand('set_hidden', { hidden: hidden.checked }));
      sections.push(
        section(t('menu.slide'), [
          row(t('slides.hide'), hidden),
          row(t('slides.layout'), el('div', { className: 'slide-layout-buttons' }, ...LAYOUTS.map(([name, label]) => {
            const b = el('button', { type: 'button', className: 'tool with-text', textContent: t(label), disabled: !deck.canAdd });
            b.addEventListener('click', () => addSlide(name));
            return b;
          })), { wide: true, hint: t('slides.layoutHint') }),
        ]),
        section(t('slides.theme'), [themes]),
      );
    } else if (list.length || editing) {
      const one = list.length === 1 ? list[0] : editing?.object;
      if (one) {
        const box = toBox(one);
        const field = (label: string, value: number, apply: (v: number) => Record<string, number>, min?: number) =>
          numberField({ value: Math.round(value * 10) / 10, label, unit: label === '°' ? '' : 'pt', step: 1, min, digits: 1,
            onChange: (v) => void attempt(() => send({ command: 'update', slide: index, objects: [{ id: one.id, ...apply(v) }] })) });
        sections.push(section(t('slides.arrange'), [
          pair(field('X', box.x, (v) => ({ x: v / fx() })), field('Y', box.y, (v) => ({ y: v / fy() }))),
          pair(field('W', box.w, (v) => ({ width: v / fx() }), 1), field('H', box.h, (v) => ({ height: v / fy() }), 1)),
          row(t('slides.rotation'), field('°', one.rotation, (v) => ({ rotation: v }))),
          el('div', { className: 'slide-arrange-buttons' },
            tool('up', t('slides.front'), () => arrange('front')), tool('next', t('slides.forward'), () => arrange('forward')),
            tool('prev', t('slides.backward'), () => arrange('backward')), tool('down', t('slides.back'), () => arrange('back'))),
        ]));
        if (['Rectangle', 'Ellipse', 'Line', 'Table'].includes(one.kind) || (one.kind === 'Text')) {
          const ids = list.map((o) => o.id);
          const style = (patch: Record<string, unknown>) => attempt(() =>
            send({ command: 'update', slide: index, objects: ids.map((oid) => ({ id: oid, ...patch })) }));
          sections.push(section(t('slides.fillLine'), [
            one.kind !== 'Line' ? row(t('slides.fill'), colorWell({ label: t('slides.fill'), value: one.fillVisible ? one.fill : null, allowNone: true,
              onChange: (v) => style(v ? { fill: v, fillVisible: true } : { fillVisible: false }) })) : null,
            row(t('slides.line'), colorWell({ label: t('slides.line'), value: one.strokeVisible ? one.stroke : null, allowNone: one.kind !== 'Line',
              onChange: (v) => style(v ? { stroke: v, strokeVisible: true } : { strokeVisible: false }) })),
          ].filter((x): x is HTMLElement => !!x)));
        }
        if (one.kind === 'Table') {
          const b = el('button', { type: 'button', className: 'pill-button', textContent: t('slides.editTable') });
          b.addEventListener('click', () => editTable(one));
          sections.push(section(t('slides.table'), [b]));
        }
      } else {
        sections.push(section(t('slides.arrange'), [
          el('div', { className: 'slide-arrange-buttons' },
            tool('up', t('slides.front'), () => arrange('front')), tool('down', t('slides.back'), () => arrange('back'))),
          el('div', { className: 'slide-arrange-buttons' }, ...([['left', 'alignLeft', 'format.alignLeft'], ['center', 'alignCenter', 'format.alignCenter'],
            ['right', 'alignRight', 'format.alignRight']] as const).map(([mode, ic, label]) => tool(ic, t(label), () => align(mode))),
            tool('up', t('slides.alignTop'), () => align('top')), tool('down', t('slides.alignBottom'), () => align('bottom'))),
        ]));
      }
      const state = textState();
      if (state) {
        const size = stepper({ value: Math.round(state.points * 2) / 2, min: 1, max: 512, label: t('slides.fontSize'), onChange: (v) => formatText({ points: v }) });
        sections.push(section(t('slides.text'), [
          row(t('format.font'), fontButton),
          row(t('slides.fontSize'), size),
          row(t('slides.textColor'), colorWell({ label: t('slides.textColor'), value: state.color, onChange: (v) => v && formatText({ color: v }) })),
          row(t('lbl.align'), segmented({ value: state.align, label: t('lbl.align'), items: [
            { value: 'left', label: t('format.alignLeft'), icon: 'alignLeft' }, { value: 'center', label: t('format.alignCenter'), icon: 'alignCenter' },
            { value: 'right', label: t('format.alignRight'), icon: 'alignRight' }], onChange: (v) => formatText({ align: v }) })),
        ]));
        fontButtonLabel.textContent = state.family;
      }
    }
    // Keep the inspector's own focus while it is rebuilt from a change made there.
    inspector.replaceChildren(...sections);
  };

  // MARK: Slide show
  type SlideShow = { close: () => void };
  /** Plays the show: full screen, or `window` in the browser window as it is; `rehearse` is the presenter view in the
   *  window with the time spent on the current slide (as the Mac's Rehearse with Presenter View). */
  const play = async (presenter: boolean, from = index, mode: { window?: boolean; rehearse?: boolean } = {}) => {
    if (mode.rehearse) { presenter = true; mode = { ...mode, window: true }; }
    if (editing) await finishEdit();
    await commitNotesNow();
    const order = deck.slides.map((s, i) => (s.hidden ? -1 : i)).filter((i) => i >= 0);
    if (!order.length) { notify(t('slides.noVisible'), 'warn'); return; }
    let at = Math.max(0, order.indexOf(from) >= 0 ? order.indexOf(from) : order.findIndex((i) => i > from));
    if (at < 0) at = 0;
    let screen: 'black' | 'white' | null = null;
    let typed = '';
    const started = Date.now();
    const main = el('div', { className: 'show-slide' });
    const next = el('div', { className: 'show-next' });
    const notesView = el('div', { className: 'show-notes', dir: 'auto' });
    const clock = el('span', { className: 'show-clock' });
    const slideClock = el('span', { className: 'show-slide-clock', hidden: !mode.rehearse });
    let slideStarted = Date.now();
    const counter = el('span', { className: 'show-counter' });
    const blank = el('div', { className: 'show-blank', hidden: true });
    const previous = tool(rtl() ? 'next' : 'prev', t('menu.previousSlide'), () => go(at - 1));
    const advance = tool(rtl() ? 'prev' : 'next', t('menu.nextSlide'), () => go(at + 1));
    const controls = el('div', { className: 'show-controls' }, previous, advance,
      tool('close', t('files.close'), () => close()));
    // A mouse click must not leave focus on a control, or Space/Enter would repeat it instead of advancing.
    controls.addEventListener('mousedown', (e) => e.preventDefault());
    const overlay = el('div', { className: `slideshow${presenter ? ' presenter' : ''}${mode.window ? ' in-window' : ''}${mode.rehearse ? ' rehearse' : ''}`,
      tabIndex: -1, role: 'dialog', aria: { label: t(mode.rehearse ? 'slides.rehearse' : presenter ? 'slides.presenter' : mode.window ? 'slides.inWindow' : 'slides.play') } },
      presenter ? el('div', { className: 'show-presenter' },
        el('div', { className: 'show-current' }, main),
        el('div', { className: 'show-side' }, el('div', { className: 'show-status' }, counter, slideClock, clock), el('h3', { textContent: t('slides.nextSlide') }), next,
          el('h3', { textContent: t('slides.notesTitle') }), notesView)) : main, blank, controls);
    const fit = (host: HTMLElement) => {
      const svg = host.querySelector('svg');
      if (!svg) return;
      const k = Math.min(host.clientWidth / deck.size.width, host.clientHeight / deck.size.height);
      svg.style.width = `${deck.size.width * k}px`;
      svg.style.height = `${deck.size.height * k}px`;
    };
    let generation = 0;
    const draw = async () => {
      const version = ++generation;
      const i = order[at];
      previous.disabled = at === 0;
      const v = await slideView(i);
      if (version !== generation) return;
      main.replaceChildren(slideNode(id, v, main));
      fit(main);
      if (presenter) {
        const n = order[at + 1];
        if (n === undefined) next.replaceChildren(el('p', { className: 'muted', textContent: t('slides.endOfShow') }));
        else {
          const preview = await slideView(n);
          if (version !== generation) return;
          next.replaceChildren(slideNode(id, preview, next));
          fit(next);
        }
        notesView.textContent = deck.slides[i]?.notes || t('slides.noNotes');
        counter.textContent = t('slides.position', { index: at + 1, count: order.length });
      }
      if (order[at + 1] !== undefined) void slideView(order[at + 1]);
    };
    const elapsed = (since: number) => {
      const s = Math.floor((Date.now() - since) / 1000);
      return `${Math.floor(s / 3600) ? Math.floor(s / 3600) + ':' : ''}${String(Math.floor(s / 60) % 60).padStart(2, '0')}:${String(s % 60).padStart(2, '0')}`;
    };
    const tick = setInterval(() => {
      clock.textContent = elapsed(started);
      slideClock.textContent = elapsed(slideStarted);
    }, 500);
    const go = (to: number) => {
      if (to >= order.length) { close(); return; }
      if (Math.max(0, to) !== at) slideStarted = Date.now();
      at = Math.max(0, to);
      screen = null;
      blank.hidden = true;
      void draw();
    };
    const close = () => {
      if (!overlay.isConnected) return;
      generation++;
      clearInterval(tick);
      document.removeEventListener('keydown', key, true);
      window.removeEventListener('resize', resize);
      if (document.fullscreenElement === overlay) void document.exitFullscreen().catch(() => {});
      overlay.remove();
      show = null;
      void select(order[at] ?? index);
    };
    const key = (e: KeyboardEvent) => {
      if ((e.key === 'Enter' || e.key === ' ') && (e.target as HTMLElement).closest('.show-controls button')) return;
      const forward = ['ArrowRight', 'ArrowDown', ' ', 'PageDown', 'n', 'N'];
      const back = ['ArrowLeft', 'ArrowUp', 'Backspace', 'PageUp', 'p', 'P'];
      if (rtl()) { forward[0] = 'ArrowLeft'; back[0] = 'ArrowRight'; }
      if (/^\d$/.test(e.key)) { typed += e.key; }
      else if (e.key === 'Enter' && typed) { go(Number(typed) - 1); typed = ''; }
      else if (e.key === 'Escape') close();
      else if (forward.includes(e.key) || e.key === 'Enter') go(at + 1);
      else if (back.includes(e.key)) go(at - 1);
      else if (e.key === 'Home') go(0);
      else if (e.key === 'End') go(order.length - 1);
      else if (['b', 'B', '.', 'w', 'W', ','].includes(e.key)) {
        const want = ['w', 'W', ','].includes(e.key) ? 'white' : 'black';
        screen = screen === want ? null : want;
        blank.hidden = !screen;
        blank.className = `show-blank ${screen ?? ''}`;
      } else return;
      if (!/^\d$/.test(e.key)) typed = '';
      e.preventDefault();
      e.stopPropagation();
    };
    const resize = () => { fit(main); if (presenter) fit(next); };
    overlay.addEventListener('click', (e) => { if (!(e.target as Element).closest('.show-side, .show-controls')) go(at + 1); });
    overlay.addEventListener('contextmenu', (e) => { e.preventDefault(); go(at - 1); });
    overlay.addEventListener('fullscreenchange', () => { if (!document.fullscreenElement && show) close(); });
    document.addEventListener('keydown', key, true);
    window.addEventListener('resize', resize);
    document.body.append(overlay);
    show = { close };
    overlay.focus();
    if (document.fullscreenEnabled && !mode.window) await overlay.requestFullscreen().catch(() => {});
    await draw();
  };

  // MARK: Files
  const save = async (format: string) => {
    if (editing) await finishEdit();
    await commitNotesNow();
    const bytes = await serial(() => call<Uint8Array>('deckSave', id, format));
    if (!(await ctx.save(bytes, format))) return;
    if (format === kind) {
      await call('deckMarkSaved', id);
      deck.status.dirty = false;
    }
    ctx.changed();
  };
  /** PDF: the deck as it is now, laid out by the engine (selectable text, one page per visible slide). A copy: the
   *  deck stays open in its own format. Slide pictures drawn by the browser are the fallback when the engine fails. */
  const exportPdf = async () => {
    if (editing) await finishEdit();
    await commitNotesNow();
    let pdf: Uint8Array;
    try {
      pdf = await call<Uint8Array>('deckPdf', id, '');
    } catch (error) {
      console.warn('Engine slide PDF:', error);
      pdf = await slideImagesPdf();
    }
    ctx.save(pdf, 'pdf');
  };
  const slideImagesPdf = async (): Promise<Uint8Array> => {
    const visible = deck.slides.map((s, i) => (s.hidden ? -1 : i)).filter((i) => i >= 0);
    if (!visible.length) throw new Error(t('slides.noVisible'));
    const k = Math.min(3, 2400 / Math.max(deck.size.width, deck.size.height));
    const width = Math.round(deck.size.width * k), height = Math.round(deck.size.height * k);
    const pages: Uint8Array[] = [];
    for (const i of visible) {
      const svg = await standaloneSvg(id, await slideView(i));
      const sized = svg.replace('<svg ', `<svg width="${width}" height="${height}" `);
      pages.push(await rasterize(sized, width, height));
    }
    const data = new Uint8Array(pages.reduce((n, p) => n + p.length, 0));
    let offset = 0;
    for (const p of pages) { data.set(p, offset); offset += p.length; }
    return call<Uint8Array>('deckImagesPdf', deck.size.width, deck.size.height, data,
      JSON.stringify(pages.map((p) => ({ length: p.length, width, height }))));
  };

  // Every slide drawn for printing (the strip draws lazily; printing needs them all).
  let printNodes: HTMLElement[] = [];
  const preparePrint = async () => {
    const nodes: HTMLElement[] = [];
    for (let i = 0; i < deck.slides.length; i++) {
      if (deck.slides[i].hidden) continue;
      const v = await slideView(i);
      nodes.push(el('div', { className: 'print-slide' }, slideNode(id, v)));
    }
    printNodes = nodes;
  };
  void (async () => {
    // Draw every slide once in the background so printing has them ready.
    for (let i = 0; i < deck.slides.length && !disposed; i++) await slideView(i).catch(() => null);
    if (!disposed) await preparePrint().catch(() => {});
  })();

  // MARK: Menus
  const editMenu = (): MenuItem[] => [
    { label: t('edit.undo'), icon: 'undo', shortcut: shortcut('Z'), run: () => attempt(() => history(true)), disabled: !deck.status.canUndo && !editing },
    { label: t('edit.redo'), icon: 'redo', shortcut: shortcut('⇧Z'), run: () => attempt(() => history(false)), disabled: !deck.status.canRedo && !editing },
    SEP,
    { label: t('slides.duplicateObjects'), icon: 'copy', run: duplicateObjects, disabled: !selection.length },
    { label: t('slides.deleteObjects'), icon: 'close', run: () => attempt(() => removeObjects(selection)), disabled: !selection.length },
    { label: t('edit.selectAll'), run: () => layer.select(objects.map((o) => String(o.id))), disabled: !objects.length },
    SEP,
    { label: t('slides.front'), run: () => arrange('front'), disabled: !selection.length },
    { label: t('slides.forward'), run: () => arrange('forward'), disabled: !selection.length },
    { label: t('slides.backward'), run: () => arrange('backward'), disabled: !selection.length },
    { label: t('slides.back'), run: () => arrange('back'), disabled: !selection.length },
  ];
  const insertMenu = (): MenuItem[] => [
    { label: t('slides.textBox'), icon: 'text', run: () => attempt(insertText) },
    { label: t('slides.shape'), icon: 'ellipse', submenu: shapeItems },
    { label: t('slides.picture'), icon: 'picture', gesture: true, run: () => pictureInput.click() },
    { label: t('slides.insertTable'), icon: 'insertRow', run: insertTable },
    { label: t('marks.title'), icon: 'signatures', run: () => attempt(insertMark) },
  ];
  const formatMenu = (): MenuItem[] => {
    const state = textState();
    return [
      { label: t('format.bold'), icon: 'bold', shortcut: shortcut('B'), checked: !!state?.bold, run: () => formatText({ bold: !state?.bold }), disabled: !state },
      { label: t('format.italic'), icon: 'italic', shortcut: shortcut('I'), checked: !!state?.italic, run: () => formatText({ italic: !state?.italic }), disabled: !state },
      { label: t('format.underline'), icon: 'underline', shortcut: shortcut('U'), checked: !!state?.underline, run: () => formatText({ underline: !state?.underline }), disabled: !state },
      SEP,
      { label: t('format.alignLeft'), icon: 'alignLeft', radio: true, checked: state?.align === 'left', run: () => formatText({ align: 'left' }), disabled: !state },
      { label: t('format.alignCenter'), icon: 'alignCenter', radio: true, checked: state?.align === 'center', run: () => formatText({ align: 'center' }), disabled: !state },
      { label: t('format.alignRight'), icon: 'alignRight', radio: true, checked: state?.align === 'right', run: () => formatText({ align: 'right' }), disabled: !state },
      { label: t('format.bulletList'), icon: 'bulletList', checked: !!state?.bullet, run: () => formatText({ bullet: !state?.bullet }), disabled: !state },
      SEP,
      { label: t('slides.theme'), submenu: themeItems },
    ];
  };
  const navigation = (): MenuItem[] => [
    ...slideItems(),
    SEP,
    { label: t('menu.previousSlide'), icon: 'prev', run: () => select(index - 1), disabled: index === 0 },
    { label: t('menu.nextSlide'), icon: 'next', run: () => select(index + 1), disabled: index >= deck.slides.length - 1 },
    { label: t('menu.firstSlide'), icon: 'first', run: () => select(0) },
    { label: t('menu.lastSlide'), icon: 'last', run: () => select(deck.slides.length - 1) },
    SEP,
    { label: t('slides.play'), icon: 'slides', gesture: true, run: () => play(false) },
    { label: t('slides.playFromStart'), gesture: true, run: () => play(false, 0) },
    { label: t('slides.presenter'), gesture: true, run: () => play(true) },
    { label: t('slides.rehearse'), run: () => play(true, index, { rehearse: true }) },
    { label: t('slides.inWindow'), run: () => play(false, index, { window: true }) },
  ];

  await select(0);

  // Keyboard on the canvas (the shell passes keys that no field or control took).
  const keydown = (e: KeyboardEvent) => {
    if (show || editing) return;
    const forward = rtl() ? 'ArrowLeft' : 'ArrowRight';
    const back = rtl() ? 'ArrowRight' : 'ArrowLeft';
    if (e.key === 'F5') void play(false, e.shiftKey ? index : 0);
    else if (e.key === 'Enter' && selection.length === 1) void open(selection[0]);
    else if (selection.length) return;
    else if (['ArrowDown', forward, 'PageDown'].includes(e.key)) void select(index + 1);
    else if (['ArrowUp', back, 'PageUp'].includes(e.key)) void select(index - 1);
    else if (e.key === 'Home') void select(0);
    else if (e.key === 'End') void select(deck.slides.length - 1);
    else return;
    e.preventDefault();
  };

  return {
    body: el('div', { className: 'slides-view' }, el('div', { className: 'slide-main' }, stage, notesPane), pictureInput),
    sidebar: el('div', { className: 'slide-strip' }, rail),
    inspector,
    startActions: [newSlideButton],
    endActions: [playButton],
    toolbar: [undoButton, redoButton, 'sep', textButton, shapeButton, pictureButton, tableButton, markButton, 'sep',
      boldButton, italicButton, underlineButton, textColor, 'sep', ...alignButtons, bulletButton, 'sep',
      prevButton, position, nextButton, 'sep', zoom.button, notesButton],
    menus: [
      { label: t('menu.edit'), items: editMenu },
      { label: t('menu.insert'), items: insertMenu },
      { label: t('menu.format'), items: formatMenu },
      { label: t('menu.slide'), items: navigation },
      { label: t('menu.view'), items: () => [...zoom.items(), SEP,
        { label: t('slides.notesTitle'), icon: 'notes', checked: notesShown, run: toggleNotes }, ...fullScreenItem()] },
    ],
    exports: [
      { ext: 'pptx', label: 'Microsoft PowerPoint', run: () => save('pptx') },
      { ext: 'odp', label: t('format.odp'), run: () => save('odp') },
      { ext: 'pdf', label: 'PDF', run: exportPdf },
    ],
    download: () => (edited || ctx.file.blank ? save(kind) : Promise.resolve(ctx.save(ctx.file.bytes, kind))),
    edited: () => edited || !!ctx.file.blank,
    dirty: () => deck.status.dirty,
    undo: () => history(true),
    redo: () => history(false),
    keydown,
    printable: () => el('div', { className: 'print-slides' }, ...printNodes.map((n) => n.cloneNode(true) as HTMLElement)),
    assistantState: () => ({ slide: index + 1, count: deck.slides.length, title: deck.slides[index]?.title.slice(0, 400),
      body: deck.slides[index]?.body.slice(0, 1500), notes: deck.slides[index]?.notes.slice(0, 600) }),
    assistantActions: () => [zoom.action(), ...slideActions(deck.slides.length, (i) => void select(i),
      () => ({ title: deck.slides[index]?.title ?? '', body: deck.slides[index]?.body ?? '', notes: deck.slides[index]?.notes ?? '' }),
      async (value, append) => {
        if (editing) await finishEdit();
        await commitNotesNow();
        const s = deck.slides[index];
        const fields = slideFields(value, append ? { title: '', body: '', notes: '' } : { title: s?.title ?? '', body: s?.body ?? '', notes: s?.notes ?? '' });
        if (append) await send({ command: 'add_slide', after: deck.slides.length - 1, layout: 'title-content', ...fields }, true);
        else await send({ command: 'edit_slide', slide: index, ...fields });
      })],
    dispose: () => {
      disposed = true;
      show?.close();
      observer.disconnect();
      clearTimeout(notesTimer);
      for (const [key, url] of mediaUrls) if (key.startsWith(`${id}:`)) { void url.then((u) => URL.revokeObjectURL(u), () => {}); mediaUrls.delete(key); }
      void call('deckClose', id).catch(() => {});
    },
  };
}
