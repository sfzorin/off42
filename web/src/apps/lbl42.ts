// LBL42 in the browser: labels on A4 sheets or a label printer, drawn and checked by the label42 core
// (rust/crates/label42/src/api.rs) through one engine export, `labelCall(name, requestJson)`, in the engine worker.
//
// LBL42 is a file app (.lbl42, the core's LabelDocument as JSON) inside the shared editor frame (shell/app.ts):
// - Start screen (shell/app.ts, the same in every app): its New tab is the template chooser: "Print on" A4 sheets or a
//   label printer (with printer and label size), categories on the left, and every template drawn by the core on its
//   sheet or laid out for that roll label, the blank label first; templates that do not fit are named under the grid.
// - Editor, the suite's standard frame (no wizard steps): the toolbar switches the canvas between the label itself and
//   the whole sheet (or roll); the data table sits under the canvas (paste, open a table, columns, numbering, copies,
//   stickers to skip on a started sheet), and columns used by the label are marked on it. The inspector shows the
//   selected element (moved and resized with the kit's ObjectLayer; text, fill, outline, shape, icon, appearance) in
//   the label view, and the sheet or printer, the check and printing in the sheet view. Every change is one Undo step.
import { call } from '../engine';
import { ensureLabelFonts } from '../fonts';
import { el, type Child } from '../dom';
import { icon } from '../icons';
import { language, t } from '../i18n';
import { type Context, type Editor, type FileApp, mayDiscard, navigate, openEditor } from '../shell/app';
import { colorWell, numberField, ObjectLayer, pair, row, section, segmented, slider, type Box, type ChangePhase, type LayerItem } from '../shell/kit';
import { attempt, busy, dropdown, notify, SEP, tool, type MenuItem, showAttached } from '../shell/ui';
import { download, MAC, message, shortcut } from '../shell/util';
import { mountUtilityAssistant, type UtilityAction, type UtilityField } from '../utility-assistant';

// MARK: - Core types (design.rs, api.rs)

type Shape = 'rectangle' | 'round' | 'oval';
type TemplateInfo = { id: string; shelf: 'home' | 'pro'; title: string; description: string; stock: string;
  width: number; height: number; perSheet: number; shape: Shape };
type StockRow = { id: string; name: string; width: number; height: number; columns: number; rows: number; perSheet?: number; shape: Shape };
type Analog = { id: string; name: string };
type Printer = { id: string; name: string; language: string; maxWidthMm: number; minWidthMm: number; defaultGapMm: number };
type MarkInfo = { id: string; name: string; category: string; unverified: boolean };
type CodeFormat = { id: string; name: string; linear: boolean };
type FontInfo = { id: string; name: string; category: string; bold: boolean };
type Palette = { id: string; en: string; ru: string; colors: string[]; fonts: string[] };
type IconInfo = { id: string; name: string; categories: string[] };
type Variant = { id: string; arrangement: string; level: number; class: string; document: Doc };

type Kind = 'text' | 'code' | 'image' | 'mark' | 'line' | 'rect' | 'ellipse' | 'polygon' | 'star' | 'scallop' | 'tag' | 'path' | 'icon';
type Stop = { offset: number; color: string };
type PatternKind = 'dots' | 'stripes' | 'grid' | 'checks' | 'waves';
type Brush = { type: 'none' } | { type: 'solid'; color: string } | { type: 'linear'; stops: Stop[]; angle?: number }
  | { type: 'radial'; stops: Stop[] } | { type: 'pattern'; pattern: PatternKind; color: string; background?: string; size?: number; angle?: number };
type Stroke = { color?: string; width?: number; dash?: number[]; round?: boolean; double?: number };
type Style = { fill?: Brush; stroke?: Stroke; opacity?: number; blend?: 'normal' | 'multiply' };
type Element = {
  id: string; name?: string; type: Kind; x: number; y: number; width: number; height: number; rotation?: number;
  locked?: boolean; hidden?: boolean; group?: string; clip?: string; style?: Style;
  content?: string; size?: number; minSize?: number; bold?: boolean; align?: 'left' | 'center' | 'right';
  valign?: 'top' | 'middle' | 'bottom'; wrap?: boolean; font?: string; tracking?: number; lineHeight?: number; caps?: boolean; arc?: number;
  format?: string; caption?: boolean; mime?: string; data?: string; symbol?: string;
  stroke?: number; fill?: boolean; radius?: number;
  sides?: number; points?: number; inner?: number; bumps?: number; depth?: number; notch?: number; hole?: number;
  d?: string; view?: [number, number]; icon?: string; weight?: number;
};
type Table = { headers: string[]; rows: string[][]; rowNumbers?: number[]; source?: string };
type Mode = 'same' | 'list' | 'numbered';
type Doc = {
  version?: number;
  label: { width: number; height: number; shape: Shape; cornerRadius?: number; bleed?: number };
  elements: Element[];
  data?: Table;
  batch: { mode: Mode; fillSheet: boolean; copies: number; copiesColumn?: string; rows?: string; count: number;
    serial: { prefix: string; start: number; step: number; digits: number; suffix: string; perCopy?: boolean } };
  output: { target: 'sheet' | 'roll'; stock: string; custom?: { gapX: number; gapY: number }; used?: number[];
    calibration: { offsetX: number; offsetY: number; scaleX: number; scaleY: number };
    printer: string; rollGap: number; media?: string; dither?: boolean };
};
type Problem = { label: number; tableRow?: number; sourceRow?: number; element: string; kind: string; message: string; labels: number };
type Report = { labels: number; pages: number; perPage: number; skipped: number; free: number; problems: Problem[];
  moreProblems: number; stock: StockRow };
type Preview = { svg: string; pages: number; slots: (number | null)[]; rows: (number | null)[]; problems: number[];
  places: [number, number, number, number][] };

const CALIBRATION_KEY = 'off42.lbl42.calibration';
const DATA_KEY = 'off42.lbl42.data';
const NUDGE = 0.5;
const MAX_TABLE_ROWS = 300;
const BROTHER_MEDIA = ['DK-22205', '62x29', '62x100'];
const SHAPES = ['rect', 'ellipse', 'polygon', 'star', 'seal', 'scallop', 'tag', 'line'] as const;
type ShapeTool = (typeof SHAPES)[number];

// MARK: - Helpers

/** One engine request; a request with a document first loads the fonts that document uses. */
async function api<T>(name: string, request: { document?: object } & Record<string, unknown> = {}): Promise<T> {
  if (request.document) await ensureLabelFonts(request.document);
  return JSON.parse(await call<string>('labelCall', name, JSON.stringify(request))) as T;
}
const lang = () => language;
const mm = (n: number) => new Intl.NumberFormat(language, { maximumFractionDigits: 2 }).format(n);
const count = (n: number) => new Intl.NumberFormat(language).format(n);
const size = (w: number, h: number) => t('lbl.size', { w: mm(w), h: mm(h) });
/** "APLI 01212 — 70 × 37.03 mm" → "APLI 01212". */
const packName = (name: string) => name.split(' — ')[0].trim();
const round2 = (v: number) => Math.round(v * 100) / 100;
const clone = <T>(value: T): T => JSON.parse(JSON.stringify(value));
const present = (children: Child[]) => children.filter((c): c is Node | string => c !== false && c !== null && c !== undefined);
const encoder = new TextEncoder();

function base64Bytes(text: string): Uint8Array {
  const binary = atob(text);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
  return bytes;
}

function bytesBase64(bytes: Uint8Array): string {
  let binary = '';
  for (let i = 0; i < bytes.length; i += 0x8000) binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(binary);
}

function svgImage(svg: string, alt: string): HTMLImageElement {
  const url = URL.createObjectURL(new Blob([svg], { type: 'image/svg+xml' }));
  const image = el('img', { src: url, alt, draggable: false });
  image.addEventListener('load', () => URL.revokeObjectURL(url), { once: true });
  image.addEventListener('error', () => URL.revokeObjectURL(url), { once: true });
  return image;
}

function loadCalibration(): { offsetX: number; offsetY: number } | null {
  try {
    const value = JSON.parse(localStorage.getItem(CALIBRATION_KEY) ?? 'null');
    return value && Number.isFinite(value.offsetX) && Number.isFinite(value.offsetY) ? value : null;
  } catch {
    return null;
  }
}

function saveCalibration(value: { offsetX: number; offsetY: number }) {
  try {
    localStorage.setItem(CALIBRATION_KEY, JSON.stringify(value));
  } catch {
    // Storage may be blocked: the correction then lasts for this tab.
  }
}

/** A compact text input for inspector rows (same height and fill as the kit's number fields). */
function textField(value: string, label: string, onInput: (value: string) => void, className = ''): HTMLInputElement {
  const input = el('input', { className: `lbl-text ${className}`.trim(), value, dir: 'auto', spellcheck: false, aria: { label } });
  input.addEventListener('input', () => onInput(input.value));
  return input;
}

/** A kit number field for a labelled inspector row: the row shows the label, the field keeps it as its accessible name. */
function num(options: Parameters<typeof numberField>[0]) {
  const { label, ...rest } = options;
  const field = numberField(rest);
  field.querySelector('input')!.setAttribute('aria-label', label ?? '');
  return field;
}

/** A compact select for inspector rows. */
function choice(value: string, label: string, options: { value: string; label: string; group?: string }[], onChange: (value: string) => void,
  className = ''): HTMLSelectElement {
  const select = el('select', { className: `lbl-select ${className}`.trim(), aria: { label } });
  const groups = new Map<string, HTMLOptGroupElement>();
  for (const o of options) {
    const option = el('option', { value: o.value, textContent: o.label });
    if (o.group) {
      if (!groups.has(o.group)) select.append(groups.set(o.group, el('optgroup', { label: o.group })).get(o.group)!);
      groups.get(o.group)!.append(option);
    } else select.append(option);
  }
  select.value = value;
  select.addEventListener('change', () => onChange(select.value));
  return select;
}

/** A checkbox with its text, as one inspector line. */
function check(checked: boolean, label: string, onChange: (value: boolean) => void, className = ''): HTMLLabelElement {
  const input = el('input', { type: 'checkbox', checked, className });
  input.addEventListener('change', () => onChange(input.checked));
  return el('label', { className: 'lbl-check' }, input, el('span', { textContent: label }));
}

/** A row of small text buttons (Arrange, Delete…). */
function actionButton(label: string, run: () => unknown, options: { icon?: string; className?: string } = {}): HTMLButtonElement {
  const b = el('button', { type: 'button', className: `lbl-action ${options.className ?? ''}`.trim() },
    options.icon ? icon(options.icon, 'icon small') : null, el('span', { textContent: label }));
  b.addEventListener('click', () => busy(b, run));
  return b;
}

function modalDialog(title: string, className: string, ...children: Child[]): HTMLDialogElement {
  const close = el('button', { type: 'button', className: 'icon-button', title: t('files.close'), aria: { label: t('files.close') } }, icon('close'));
  const dialog = el('dialog', { className: `dialog lbl-dialog ${className}`, aria: { label: title } },
    el('header', { className: 'lbl-dialog-head' }, el('h2', { textContent: title }), close), ...children);
  close.addEventListener('click', () => dialog.close());
  dialog.addEventListener('click', (e) => {
    if (e.target !== dialog) return;
    const r = dialog.getBoundingClientRect();
    if (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom) dialog.close();
  });
  dialog.addEventListener('close', () => dialog.remove());
  document.body.append(dialog);
  showAttached(dialog);
  return dialog;
}

const ICON_OF: Record<Kind, string> = { text: 'text', code: 'qr', image: 'picture', mark: 'mark', line: 'line', rect: 'frame', ellipse: 'ellipse',
  polygon: 'frame', star: 'frame', scallop: 'ellipse', tag: 'frame', path: 'pen', icon: 'labels' };
const isShape = (e: Element) => ['rect', 'ellipse', 'polygon', 'star', 'scallop', 'tag', 'path'].includes(e.type);
const hasOutline = (e: Element) => isShape(e) || e.type === 'line';

// MARK: - Catalogue (loaded once per page)

type Catalogue = { templates: TemplateInfo[]; printers: Printer[]; marks: MarkInfo[]; formats: CodeFormat[]; fonts: FontInfo[];
  palettes: Palette[]; iconCategories: { id: string; name: string }[] };
let catalogueLoad: Promise<Catalogue> | null = null;
let catalogueLang = '';
function catalogue(): Promise<Catalogue> {
  if (!catalogueLoad || catalogueLang !== lang()) {
    catalogueLang = lang();
    catalogueLoad = Promise.all([
      api<TemplateInfo[]>('templates', { lang: lang() }), api<Printer[]>('printers'), api<MarkInfo[]>('symbols', { lang: lang() }),
      api<CodeFormat[]>('formats'), api<FontInfo[]>('fonts'), api<Palette[]>('palettes'), api<{ id: string; name: string }[]>('iconCategories', { lang: lang() }),
    ]).then(([templates, printers, marks, formats, fonts, palettes, iconCategories]) => ({ templates, printers, marks, formats, fonts, palettes, iconCategories }));
    catalogueLoad.catch(() => { catalogueLoad = null; });
  }
  return catalogueLoad;
}
const stockCache = new Map<string, Promise<{ stock: StockRow; analogs: Analog[] }>>();
function stockInfo(id: string) {
  if (!stockCache.has(id)) {
    const load = api<{ stock: StockRow; analogs: Analog[] }>('stock', { id });
    load.catch(() => stockCache.delete(id));
    stockCache.set(id, load);
  }
  return stockCache.get(id)!;
}
const paletteName = (p: Palette) => (lang() === 'ru' ? p.ru : p.en);

/** A sample of a finished label, drawn by the core, in a fixed-height art box. */
function labelArt(doc: Doc | Promise<Doc>, info: { width: number; height: number; shape: Shape }, alt: string): HTMLElement {
  const art = el('span', { className: `lbl-sample shape-${info.shape}` });
  art.style.aspectRatio = `${info.width} / ${info.height}`;
  art.style.width = `min(100%, ${Math.round((112 * info.width) / info.height)}px)`;
  Promise.resolve(doc).then((d) => api<string>('labelSvg', { document: d, index: 0 }))
    .then((svg) => art.append(svgImage(svg, alt)), () => art.append(icon('warn')));
  return el('span', { className: 'lbl-card-art' }, art);
}

// MARK: - Opening a label

/** The template a new label was opened from (for its layout variants); keyed by the file object handed to the frame. */
const templateOf = new WeakMap<object, string>();

async function openLabel(app: FileApp, doc: Doc, title: string, template?: string) {
  navigate(app.id);
  if (!(await mayDiscard(app))) return;
  const file = { name: `${title.replace(/[\\/:*?"<>|]+/g, '-').trim() || 'label'}.lbl42`, bytes: encoder.encode(JSON.stringify(doc)), blank: true };
  if (template) templateOf.set(file, template);
  await openEditor(app, file);
}

/** Puts a design on another sheet without a template: the label takes the sheet's size, elements keep relative places. */
function fitToStock(d: Doc, s: StockRow) {
  const kx = s.width / d.label.width;
  const ky = s.height / d.label.height;
  for (const e of d.elements) {
    e.x = round2(e.x * kx);
    e.width = round2(e.width * kx);
    e.y = round2(e.y * ky);
    e.height = round2(e.height * ky);
  }
  d.label.width = s.width;
  d.label.height = s.height;
  d.label.shape = s.shape;
  d.output.stock = s.id;
  d.output.target = 'sheet';
  d.output.used = [];
}

// MARK: - Home: the template chooser in the start screen's New tab

/** Where new labels go, remembered for this viewer: A4 sheets, or a roll in one label printer at one label size. */
type HomePrefs = { target: 'sheet' | 'roll'; printer: string; size: string; shelf: 'all' | 'home' | 'pro' };
const HOME_KEY = 'off42.lbl42.home';
/** Common roll label sizes (width × length, mm); Brother QL takes its DK rolls only. */
const ROLL_SIZES = ['62x29', '62x100', '50x30', '58x40', '100x50', '100x150'];
const parseSize = (s: string) => s.split('x').map(Number) as [number, number];

function loadHomePrefs(cat: Catalogue): HomePrefs {
  let stored: Partial<HomePrefs> = {};
  try { stored = JSON.parse(localStorage.getItem(HOME_KEY) ?? '{}') ?? {}; } catch { /* storage may be blocked */ }
  const printer = cat.printers.find((p) => p.id === stored.printer) ?? cat.printers.find((p) => p.language === 'brother-raster') ?? cat.printers[0];
  const prefs: HomePrefs = { target: stored.target === 'roll' ? 'roll' : 'sheet', printer: printer.id, size: stored.size ?? '62x29',
    shelf: stored.shelf === 'home' || stored.shelf === 'pro' ? stored.shelf : 'all' };
  if (!rollSizes(printer).includes(prefs.size)) prefs.size = rollSizes(printer)[0];
  return prefs;
}

function saveHomePrefs(prefs: HomePrefs) {
  try { localStorage.setItem(HOME_KEY, JSON.stringify(prefs)); } catch { /* the choice then lasts for this tab */ }
}

function rollSizes(printer: Printer): string[] {
  if (printer.language === 'brother-raster') return ['62x29', '62x100'];
  return ROLL_SIZES.filter((s) => { const [w] = parseSize(s); return w <= printer.maxWidthMm && w >= printer.minWidthMm; });
}

/** Fills the LBL42 home screen: one heading, where the labels are printed, and the templates for that sheet or roll. */
export function setupLabelHome(app: FileApp) {
  // The start screen's New tab is the chooser (its blank card is the core's blank template, drawn first).
  const gallery = el('div', { className: 'lbl-choose', aria: { label: t('lbl.chooseTitle') }, role: 'group' },
    el('p', { className: 'muted lbl-empty' }, el('span', { className: 'spinner' })));
  app.newPane!.replaceChildren(gallery);
  catalogue().then((cat) => buildGallery(app, cat, gallery))
    .catch((error) => gallery.replaceChildren(el('p', { className: 'lbl-empty', textContent: message(error) })));
  // Like the other apps' assistants, the label assistant exists once its screen has been shown.
  const mountWhenShown = () => {
    if (app.section.hidden) return false;
    mountAssistant(app);
    return true;
  };
  if (!mountWhenShown()) {
    const watch = new MutationObserver(() => { if (mountWhenShown()) watch.disconnect(); });
    watch.observe(app.section, { attributes: true, attributeFilter: ['hidden'] });
  }
}

/** A template card: the template drawn on its whole A4 sheet (or as one roll label), its name and what it is for. */
function templateCard(info: TemplateInfo, art: HTMLElement, line: string, open: () => Promise<void>): HTMLElement {
  const node = el('button', { type: 'button', className: 'lbl-card', dataset: { template: info.id } }, art,
    el('span', { className: 'lbl-card-body' }, el('span', { className: 'lbl-card-title', textContent: info.title }),
      el('span', { className: 'lbl-card-text', textContent: info.description }),
      line ? el('span', { className: 'lbl-buy', textContent: line }) : null));
  node.addEventListener('click', () => busy(node, open));
  return node;
}

/** The whole A4 sheet a template prints on, drawn by the core. */
function sheetArt(doc: Promise<Doc>, alt: string): HTMLElement {
  const art = el('span', { className: 'lbl-thumb sheet' });
  doc.then((d) => api<Preview>('sheetPreview', { document: d, index: 0 }))
    .then((p) => art.append(svgImage(p.svg, alt)), () => art.append(icon('warn')));
  return el('span', { className: 'lbl-card-art' }, art);
}

function buildGallery(app: FileApp, cat: Catalogue, root: HTMLElement) {
  const prefs = loadHomePrefs(cat);
  const cards = el('div', { className: 'lbl-cards' });
  const note = el('p', { className: 'lbl-nofit muted' });
  const printerRow = el('div', { className: 'lbl-printer-row' });
  const target = segmented<'sheet' | 'roll'>({ value: prefs.target, label: t('lbl.printOn'), items: [
    { value: 'sheet', label: t('lbl.targetSheet') }, { value: 'roll', label: t('lbl.targetRoll') }],
  onChange: (value) => { prefs.target = value; update(); } });
  target.classList.add('lbl-home-target');
  const shelves = (['all', 'home', 'pro'] as const).map((shelf) => {
    const b = el('button', { type: 'button', className: 'lbl-cat', dataset: { shelf },
      textContent: shelf === 'all' ? t('lbl.catAll') : shelf === 'home' ? t('lbl.shelfHome') : t('lbl.shelfPro') });
    b.addEventListener('click', () => { prefs.shelf = shelf; update(); });
    return b;
  });
  root.replaceChildren(
    el('div', { className: 'lbl-choose-head' },
      el('div', {}, el('h2', { textContent: t('lbl.chooseTitle') }), el('p', { className: 'muted', textContent: t('lbl.chooseText') })),
      el('div', { className: 'lbl-print-on' }, el('span', { className: 'kit-label', textContent: t('lbl.printOn') }), target)),
    printerRow,
    el('div', { className: 'lbl-choose-body' }, el('nav', { className: 'lbl-cats', aria: { label: t('lbl.chooseTitle') } }, ...shelves),
      el('div', {}, cards, note)));

  let generation = 0;
  const update = () => {
    saveHomePrefs(prefs);
    const mine = ++generation;
    target.set(prefs.target);
    shelves.forEach((b) => b.setAttribute('aria-current', String(b.dataset.shelf === prefs.shelf)));
    // The blank label comes first, as on every start screen.
    const shown = cat.templates.filter((x) => prefs.shelf === 'all' || x.shelf === prefs.shelf)
      .sort((a, b) => Number(b.id === 'blank') - Number(a.id === 'blank'));
    note.textContent = '';
    if (prefs.target === 'sheet') {
      printerRow.replaceChildren();
      printerRow.hidden = true;
      cards.className = 'lbl-cards sheets';
      cards.replaceChildren(...shown.map((info) => {
        const doc = api<Doc>('template', { id: info.id, lang: lang() });
        const art = info.stock === 'roll' ? labelArt(doc, info, info.title) : sheetArt(doc, info.title);
        const line = info.stock === 'roll' ? t('lbl.rollBuy', { size: size(info.width, info.height) })
          : t('lbl.perSheet', { count: count(info.perSheet), size: size(info.width, info.height) });
        return templateCard(info, art, line, async () => openLabel(app, await doc, info.title, info.id));
      }));
      return;
    }
    // A label printer: the printer and the label size, then every template laid out for that label (core `gallery`).
    const printer = cat.printers.find((p) => p.id === prefs.printer) ?? cat.printers[0];
    const [width, height] = parseSize(prefs.size);
    printerRow.hidden = false;
    printerRow.replaceChildren(icon('print'),
      row(t('lbl.printer'), choice(printer.id, t('lbl.printer'), cat.printers.map((p) => ({ value: p.id, label: p.name })), (value) => {
        prefs.printer = value;
        const sizes = rollSizes(cat.printers.find((p) => p.id === value)!);
        if (!sizes.includes(prefs.size)) prefs.size = sizes[0];
        update();
      }, 'lbl-home-printer')),
      row(t('lbl.rollSize'), choice(prefs.size, t('lbl.rollSize'), rollSizes(printer).map((s) => ({ value: s, label: size(...parseSize(s)) })),
        (value) => { prefs.size = value; update(); }, 'lbl-home-size')));
    cards.className = 'lbl-cards rolls';
    cards.replaceChildren(el('p', { className: 'muted lbl-empty' }, el('span', { className: 'spinner' })));
    api<{ templates: { template: TemplateInfo; variants: Variant[] }[] }>('gallery', { lang: lang(), width, height, shape: 'rectangle', printer: printer.id })
      .then((found) => {
        if (mine !== generation) return;
        const fits = found.templates.filter((x) => x.variants.length && shown.some((s) => s.id === x.template.id))
          .sort((a, b) => Number(b.template.id === 'blank') - Number(a.template.id === 'blank'));
        const misses = found.templates.filter((x) => !x.variants.length && shown.some((s) => s.id === x.template.id));
        cards.replaceChildren(...fits.map(({ template, variants }) => {
          const doc = variants[0].document;
          doc.output.target = 'roll';
          doc.output.printer = printer.id;
          if (printer.language === 'brother-raster') doc.output.media = prefs.size;
          else delete doc.output.media;
          return templateCard(template, labelArt(doc, doc.label, template.title), '', () => openLabel(app, doc, template.title, template.id));
        }));
        note.textContent = misses.length ? t('lbl.notFit', { size: size(width, height), list: misses.map((x) => x.template.title).join(', ') }) : '';
      }, (error) => { if (mine === generation) cards.replaceChildren(el('p', { className: 'lbl-empty', textContent: message(error) })); });
  };
  update();
}

function stockRow(s: StockRow, onPick: () => unknown): HTMLButtonElement {
  const mini = el('span', { className: `lbl-mini shape-${s.shape}` });
  mini.style.aspectRatio = `${s.width} / ${s.height}`;
  const node = el('button', { type: 'button', className: 'lbl-stock-row', dataset: { stock: s.id } }, mini,
    el('span', { className: 'lbl-stock-name', textContent: packName(s.name) }),
    el('span', { className: 'lbl-stock-size', textContent: t('lbl.perSheet', { count: count(s.perSheet ?? s.columns * s.rows), size: size(s.width, s.height) }) }));
  node.addEventListener('click', () => busy(node, onPick));
  return node;
}

// MARK: - Editor

/** The open label editor, for the assistant (one LBL42 editor at a time). */
let active: { api: EditorApi } | null = null;
type EditorApi = {
  doc: () => Doc; report: () => Report | null; summary: () => string; selected: () => string[];
  edit: (mutate: (d: Doc) => void) => Promise<void>; setTable: (table: Table) => Promise<void>; selectElement: (id: string) => void;
  sheetPdf: (test: boolean) => Promise<void>; printerFile: () => Promise<void>; save: () => void; fitStock: (s: StockRow) => Promise<void>;
  fields: () => UtilityField[];
};

export async function viewLabel(ctx: Context): Promise<Editor> {
  const cat = await catalogue();
  let doc: Doc;
  if (ctx.file.bytes.length) {
    try {
      doc = JSON.parse(new TextDecoder().decode(ctx.file.bytes));
    } catch (error) {
      throw new Error(t('lbl.badFile', { error: message(error) }));
    }
  } else {
    doc = await api<Doc>('template', { id: 'blank', lang: lang() });
  }
  await api('validate', { document: doc });
  doc.elements ??= [];
  doc.output.used ??= [];
  const stored = loadCalibration();
  if (stored && !doc.output.calibration.offsetX && !doc.output.calibration.offsetY) Object.assign(doc.output.calibration, stored);
  const template = templateOf.get(ctx.file);

  // History: JSON snapshots; typing into one field within a second is one step.
  const undoStack: string[] = [];
  const redoStack: string[] = [];
  // A template that has not been changed closes without asking.
  let saved = JSON.stringify(doc);
  const initial = JSON.stringify(doc);
  let lastKey = '';
  let lastAt = 0;
  let dragBase: string | null = null;

  let report: Report | null = null;
  let preview: Preview | null = null;
  let page = 0;
  let current = 0;
  let selected: string[] = [];
  let view: 'sheet' | 'label' = 'label';
  let variants: Variant[] | null = null;
  let variantsFor = '';
  let disposed = false;

  const fileStem = () => ctx.stem().replace(/[\\/:*?"<>|]+/g, '-').trim() || 'label';
  const element = (id: string) => doc.elements.find((e) => e.id === id);
  const selection = () => selected.map(element).filter((e): e is Element => !!e);
  const headers = () => doc.data?.headers ?? [];

  /** One Undo step: `key` merges quick successive changes of the same field (typing). */
  function edit(mutate: (d: Doc) => void, options: { key?: string; delay?: number; rebuild?: boolean } = {}) {
    const before = JSON.stringify(doc);
    mutate(doc);
    const after = JSON.stringify(doc);
    if (after === before) return pending;
    const now = Date.now();
    if (!(options.key && options.key === lastKey && now - lastAt < 1200)) {
      undoStack.push(before);
      if (undoStack.length > 200) undoStack.shift();
    }
    lastKey = options.key ?? '';
    lastAt = now;
    redoStack.length = 0;
    selected = selected.filter((id) => element(id));
    if (options.rebuild !== false) rebuildPanels();
    else updateTools();
    ctx.changed();
    return changed(options.delay ?? 0);
  }

  function restore(json: string) {
    doc = JSON.parse(json);
    selected = selected.filter((id) => element(id));
    lastKey = '';
    rebuildPanels(true);
    ctx.changed();
    return changed(0);
  }
  const undo = () => {
    const prev = undoStack.pop();
    if (prev === undefined) return;
    redoStack.push(JSON.stringify(doc));
    return restore(prev);
  };
  const redo = () => {
    const next = redoStack.pop();
    if (next === undefined) return;
    undoStack.push(JSON.stringify(doc));
    return restore(next);
  };

  // MARK: Layout pieces

  const dataPanel = el('div', { className: 'lbl-data-panel', aria: { label: t('lbl.data') } });
  const dataSummary = el('span', { className: 'lbl-data-sum' });
  const checkBox = el('div', { className: 'lbl-check-box', role: 'status' });
  const inspector = el('div', { className: 'lbl-inspector' });
  const desk = el('div', { className: 'lbl-desk' });
  const pager = el('div', { className: 'lbl-pager' });
  const statusText = el('span', { className: 'lbl-summary', role: 'status' });
  const problemsButton = el('button', { type: 'button', className: 'lbl-problems-button', hidden: true });
  const status = el('div', { className: 'lbl-status' }, statusText, el('span', { className: 'lbl-status-gap' }), pager, problemsButton);
  const bigCanvas = labelCanvas('big');
  const caption = el('p', { className: 'lbl-caption' });
  const stage = el('div', { className: 'lbl-stage' }, desk, el('div', { className: 'lbl-label-view' }, bigCanvas.element, caption));
  const body = el('div', { className: 'lbl-center', dataset: { view } }, stage, status, dataPanel);
  const editPanels = el('div', { className: 'lbl-panels' });

  dropdown(problemsButton, () => (report?.problems ?? []).slice(0, 30).map((p) => ({
    label: `${t('lbl.labelN', { n: p.label + 1 })}${p.sourceRow !== undefined ? ', ' + t('lbl.row', { n: p.sourceRow }) : ''}: ${p.message}`,
    icon: 'warn', run: () => {
      if (element(p.element)) selected = [p.element];
      selectLabel(p.label);
      rebuildPanels();
    },
  })), { label: t('lbl.problems') });

  // MARK: Label canvas: the label drawn by the core with the kit's object layer over it

  /** Table columns get colours; a text or code that takes a column is marked on the label with the same colour. */
  const COLUMN_COLOURS = ['#d9822b', '#3b6fd9', '#2e9e6a', '#b5479b', '#7a5af8', '#c2410c'];
  const columnColour = (name: string) => (name === 'serial' ? '#6b7280'
    : COLUMN_COLOURS[Math.max(0, headers().indexOf(name)) % COLUMN_COLOURS.length]);
  /** The columns (and the serial number) an element's content takes. */
  const columnsOf = (e: Element) => [...(e.content ?? '').matchAll(/\{\s*([^{}]+?)\s*\}/g)].map((m) => m[1])
    .filter((name) => headers().includes(name) || (name === 'serial' && doc.batch.mode === 'numbered'));

  function labelCanvas(kind: 'big' | 'small') {
    const frame = el('div', { className: `lbl-art shape-${doc.label.shape}` });
    const holder = el('div', { className: `lbl-canvas ${kind}` }, frame);
    let scale = 4;
    const layer = new ObjectLayer({
      width: doc.label.width, height: doc.label.height, scale: () => scale, nudge: 0.5,
      onSelect: (ids) => select(groupOf(ids)),
      onChange: (changes, phase) => moveElements(changes, phase),
      onDelete: (ids) => removeElements(ids),
      onOpen: (id) => {
        select([id]);
        inspector.querySelector<HTMLTextAreaElement>('.lbl-content')?.focus();
      },
    });
    const binds = el('div', { className: 'lbl-binds', aria: { hidden: 'true' } });
    frame.append(layer.element, binds);
    const placeBinds = () => {
      binds.replaceChildren(...doc.elements.filter((e) => !e.hidden).flatMap((e) => {
        const names = columnsOf(e);
        if (!names.length) return [];
        const box = el('span', { className: 'lbl-bind' });
        Object.assign(box.style, { left: `${e.x * scale}px`, top: `${e.y * scale}px`, width: `${e.width * scale}px`, height: `${e.height * scale}px` });
        box.style.setProperty('--bind', columnColour(names[0]));
        box.append(...names.map((name) => {
          const chip = el('span', { className: 'lbl-bind-chip', textContent: name === 'serial' ? t('lbl.numbering') : name, dir: 'auto' });
          chip.style.background = columnColour(name);
          return chip;
        }));
        return [box];
      }));
    };
    const fit = () => {
      const w = doc.label.width, h = doc.label.height;
      const pad = kind === 'big' ? 48 : 20;
      const box = holder.getBoundingClientRect();
      const availW = Math.max(60, box.width - pad * 2);
      const availH = kind === 'big' ? Math.max(60, box.height - pad * 2) : Math.min(300, Math.max(140, availW * 0.9));
      scale = Math.max(0.5, Math.min(availW / w, availH / h, kind === 'big' ? 24 : 12));
      frame.style.width = `${w * scale}px`;
      frame.style.height = `${h * scale}px`;
      frame.className = `lbl-art shape-${doc.label.shape}`;
      layer.setSize(w, h);
      placeBinds();
    };
    const observer = new ResizeObserver(() => fit());
    observer.observe(holder);
    return {
      element: holder, layer,
      render(svg: string) {
        fit();
        const image = svgImage(svg, t('lbl.label'));
        image.className = 'lbl-art-image';
        frame.querySelector('.lbl-art-image')?.remove();
        frame.prepend(image);
      },
      items(items: LayerItem[], ids: string[]) {
        layer.setItems(items);
        layer.select(ids, false);
        placeBinds();
      },
      fit,
      dispose: () => observer.disconnect(),
    };
  }
  const canvases = [bigCanvas];

  const layerItems = (): LayerItem[] => doc.elements.filter((e) => !e.hidden).map((e) => ({
    id: e.id, x: e.x, y: e.y, w: e.width, h: e.height, rotation: e.rotation || 0, locked: !!e.locked,
    keepRatio: e.type === 'code' || e.type === 'mark' || e.type === 'icon', label: elementTitle(e),
  }));
  const syncLayers = () => {
    const items = layerItems();
    for (const c of canvases) c.items(items, selected);
  };

  /** Selecting one element of a group selects the whole group. */
  function groupOf(ids: string[]): string[] {
    const groups = new Set(ids.map((id) => element(id)?.group).filter(Boolean));
    return [...new Set([...ids, ...doc.elements.filter((e) => e.group && groups.has(e.group)).map((e) => e.id)])];
  }

  function select(ids: string[]) {
    selected = ids.filter((id) => element(id));
    syncLayers();
    rebuildPanels();
    ctx.changed();
  }

  function moveElements(changes: { id: string; box: Box }[], phase: ChangePhase) {
    if (phase === 'preview' && dragBase === null) dragBase = JSON.stringify(doc);
    for (const { id, box } of changes) {
      const e = element(id);
      if (!e) continue;
      e.x = round2(box.x);
      e.y = round2(box.y);
      e.width = round2(Math.max(0, box.w));
      e.height = round2(Math.max(0, box.h));
      e.rotation = round2(box.rotation ?? 0) || undefined;
    }
    if (phase === 'preview') {
      scheduleLabel();
      return;
    }
    // A drag has its state from the first preview; an arrow nudge (no preview) the state captured on keydown.
    const before = dragBase ?? lastNudgeBase;
    dragBase = null;
    lastNudgeBase = null;
    if (before !== null && before !== JSON.stringify(doc)) {
      undoStack.push(before);
      redoStack.length = 0;
      lastKey = '';
    }
    rebuildPanels();
    ctx.changed();
    changed(0);
  }
  // Arrow keys move items before the layer reports them: keep the state before each nudge.
  let lastNudgeBase: string | null = null;
  for (const c of canvases) c.layer.element.addEventListener('keydown', (e) => {
    if (e.key.startsWith('Arrow') && selected.length) lastNudgeBase = JSON.stringify(doc);
  }, { capture: true });

  function removeElements(ids: string[]) {
    const all = groupOf(ids);
    edit((d) => {
      d.elements = d.elements.filter((e) => !all.includes(e.id));
      for (const e of d.elements) if (e.clip && all.includes(e.clip)) delete e.clip;
    });
    selected = [];
    rebuildPanels();
  }

  // MARK: Rendering from the core

  let generation = 0;
  let refreshTimer: ReturnType<typeof setTimeout> | undefined;
  let pending: Promise<void> = Promise.resolve();
  let waiting: (() => void)[] = [];
  /** The document changed: redraw after a short pause. `pending` resolves once the redraw that includes it is done. */
  function changed(delay = 220): Promise<void> {
    clearTimeout(refreshTimer);
    pending = new Promise((resolve) => waiting.push(resolve));
    refreshTimer = setTimeout(() => {
      const done = waiting;
      waiting = [];
      refresh().finally(() => done.forEach((resolve) => resolve()));
    }, delay);
    return pending;
  }

  let labelTimer: ReturnType<typeof setTimeout> | undefined;
  let labelBusy = false;
  /** While dragging: redraw only the label, at most one request at a time. */
  function scheduleLabel() {
    clearTimeout(labelTimer);
    labelTimer = setTimeout(async () => {
      if (labelBusy) { scheduleLabel(); return; }
      labelBusy = true;
      try {
        const svg = await api<string>('labelSvg', { document: doc, index: current });
        if (dragBase !== null) for (const c of canvases) c.render(svg);
      } catch { /* the full refresh reports problems */ } finally { labelBusy = false; }
    }, 40);
  }

  async function refresh() {
    if (disposed) return;
    const mine = ++generation;
    const snapshot = clone(doc);
    try {
      const nextReport = await api<Report>('check', { document: snapshot });
      if (mine !== generation) return;
      report = nextReport;
      current = Math.min(current, Math.max(0, report.labels - 1));
      let nextPreview: Preview | null = null;
      if (snapshot.output.target === 'sheet') {
        page = Math.min(page, Math.max(0, report.pages - 1));
        nextPreview = await api<Preview>('sheetPreview', { document: snapshot, index: page });
      }
      const labelSvg = await api<string>('labelSvg', { document: snapshot, index: current });
      const roll = snapshot.output.target === 'roll'
        ? await Promise.all(Array.from({ length: Math.min(report.labels, 6) }, (_, i) => api<string>('labelSvg', { document: snapshot, index: i })))
        : [];
      if (mine !== generation) return;
      preview = nextPreview;
      renderSummary();
      if (preview) renderSheet(preview);
      else renderRoll(roll);
      for (const c of canvases) c.render(labelSvg);
      syncLayers();
      renderCaption();
      markTableRows();
      body.dataset.ready = String(mine);
    } catch (error) {
      if (mine !== generation) return;
      report = null;
      statusText.replaceChildren(icon('warn', 'icon small'), el('span', { className: 'lbl-error', textContent: message(error) }));
      status.classList.add('has-problems');
      body.dataset.ready = String(mine);
    }
  }

  function renderSummary() {
    if (!report) return;
    const r = report;
    const parts: string[] = [t('lbl.sumLabels', { count: count(r.labels) })];
    if (doc.output.target === 'sheet') {
      parts.push(t('lbl.sumSheets', { count: count(r.pages) }));
      if (r.skipped) parts.push(t('lbl.sumSkipped', { count: count(r.skipped) }));
      parts.push(t('lbl.sumFree', { count: count(r.free) }));
    } else parts.push(t('lbl.sumRoll'));
    const n = r.problems.reduce((sum, p) => sum + p.labels, 0) + r.moreProblems;
    statusText.replaceChildren(icon(n ? 'warn' : 'check', 'icon small'), el('span', { textContent: parts.join(' · ') }));
    status.classList.toggle('has-problems', n > 0);
    problemsButton.hidden = !n;
    problemsButton.replaceChildren(icon('warn', 'icon small'), el('span', { textContent: t('lbl.sumProblems', { count: count(n) }) }), icon('down', 'icon small'));
    statusText.title = n ? '' : t('lbl.sumOk');
    dataSummary.textContent = t('lbl.sumLabels', { count: count(r.labels) });
    checkBox.classList.toggle('bad', n > 0);
    checkBox.replaceChildren(icon(n ? 'warn' : 'check', 'icon small'), el('span', { textContent: n
      ? [t('lbl.sumProblems', { count: count(n) }), ...r.problems.slice(0, 3).map((p) => `${t('lbl.labelN', { n: p.label + 1 })}: ${p.message}`)].join('\n')
      : `${t('lbl.sumOk')} · ${parts.join(' · ')}` }));
  }

  /** The sheet place (across pages) of label `index`, given the used places on the first sheet. */
  function placeOf(index: number): { page: number; slot: number } {
    const capacity = report?.perPage || 1;
    const used = [...new Set(doc.output.used ?? [])].filter((u) => u < capacity).sort((a, b) => a - b);
    let position = index;
    for (const u of used) if (u <= position) position += 1;
    return { page: Math.floor(position / capacity), slot: position % capacity };
  }

  function renderPager(pages: number) {
    pager.replaceChildren();
    if (pages <= 1) return;
    const prev = tool('prev', t('lbl.prevSheet'), () => { page -= 1; return refresh(); });
    const next = tool('next', t('lbl.nextSheet'), () => { page += 1; return refresh(); });
    prev.disabled = page === 0;
    next.disabled = page >= pages - 1;
    pager.append(prev, el('span', { className: 'lbl-page', textContent: t('lbl.sheetOf', { page: count(page + 1), pages: count(pages) }) }), next);
  }

  function renderSheet(p: Preview) {
    renderPager(p.pages);
    const used = new Set(page === 0 ? doc.output.used ?? [] : []);
    const problems = new Set(p.problems);
    const sheet = el('div', { className: 'lbl-sheet' }, svgImage(p.svg, t('lbl.sheet')));
    p.places.forEach(([x, y, w, h], slot) => {
      const label = p.slots[slot];
      const isUsed = used.has(slot);
      const state = isUsed ? t('lbl.placeUsed') : label === null ? t('lbl.placeFree') : t('lbl.placeLabel', { n: label + 1 });
      const place = el('button', {
        type: 'button', className: 'lbl-place', title: `${t('lbl.place', { n: slot + 1 })}: ${state}`,
        dataset: { slot: String(slot) }, aria: { label: `${t('lbl.place', { n: slot + 1 })}: ${state}` },
      });
      place.classList.toggle('used', isUsed);
      place.classList.toggle('filled', label !== null);
      place.classList.toggle('problem', problems.has(slot));
      place.classList.toggle('current', label !== null && label === current);
      Object.assign(place.style, { left: `${(x / 210) * 100}%`, top: `${(y / 297) * 100}%`, width: `${(w / 210) * 100}%`, height: `${(h / 297) * 100}%` });
      if (doc.label.shape !== 'rectangle') place.style.borderRadius = '50%';
      place.addEventListener('click', () => { if (label !== null) selectLabel(label); });
      place.addEventListener('dblclick', () => { if (label !== null) setView('label'); });
      sheet.append(place);
    });
    const hint = el('p', { className: 'lbl-desk-hint', textContent: t('lbl.sheetHint') });
    desk.replaceChildren(sheet, hint);
  }

  function selectLabel(index: number) {
    current = index;
    if (doc.output.target === 'sheet' && report) page = placeOf(index).page;
    const row = labelRow(index);
    if (row !== null) dataPanel.querySelector<HTMLElement>(`tr[data-row="${row}"]`)?.scrollIntoView({ block: 'nearest' });
    refresh();
  }

  /** The table row label `index` shows, from the sheet preview when it is on the page shown. */
  function labelRow(index: number): number | null {
    if (preview) {
      const slot = preview.slots.indexOf(index);
      if (slot >= 0) return preview.rows[slot];
    }
    return report?.problems.find((p) => p.label === index)?.tableRow ?? null;
  }

  function renderRoll(svgs: string[]) {
    renderPager(1);
    const strip = el('div', { className: 'lbl-roll' });
    strip.style.setProperty('--gap', `${Math.max(doc.output.rollGap, 0.6) * 3}px`);
    svgs.forEach((svg, i) => {
      const b = el('button', { type: 'button', className: `lbl-roll-label${i === current ? ' current' : ''}`, dataset: { label: String(i) },
        aria: { label: t('lbl.placeLabel', { n: i + 1 }) } }, svgImage(svg, t('lbl.placeLabel', { n: i + 1 })));
      b.style.aspectRatio = `${doc.label.width} / ${doc.label.height}`;
      b.style.width = `min(100%, ${Math.round(Math.min(360, 160 * (doc.label.width / doc.label.height)))}px)`;
      if (report?.problems.some((p) => p.label === i)) b.classList.add('problem');
      b.addEventListener('click', () => selectLabel(i));
      b.addEventListener('dblclick', () => setView('label'));
      strip.append(b);
    });
    if (report && report.labels > svgs.length) strip.append(el('p', { className: 'lbl-desk-hint', textContent: t('lbl.rollMore', { count: count(report.labels - svgs.length) }) }));
    desk.replaceChildren(strip, el('p', { className: 'lbl-desk-hint', textContent: t('lbl.rollHint') }));
  }

  function renderCaption() {
    const row = labelRow(current);
    const source = row !== null ? doc.data?.rowNumbers?.[row] ?? row + 1 : null;
    caption.textContent = report && report.labels
      ? [t('lbl.labelOf', { n: count(current + 1), count: count(report.labels) }),
        source !== null && doc.batch.mode === 'list' ? t('lbl.row', { n: source }) : '', size(doc.label.width, doc.label.height)]
        .filter(Boolean).join(' · ')
      : t('lbl.noLabels');
  }

  function setView(next: 'sheet' | 'label') {
    if (view === next) return;
    view = next;
    body.dataset.view = view;
    viewControl.set(view);
    bigCanvas.fit();
    rebuildPanels();
  }

  /** The data table under the canvas, shown or hidden; the choice is kept for this viewer. */
  function showData(show: boolean) {
    dataPanel.hidden = !show;
    dataToggle.setAttribute('aria-pressed', String(show));
    try { localStorage.setItem(DATA_KEY, show ? '1' : '0'); } catch { /* the choice then lasts for this editor */ }
    requestAnimationFrame(() => bigCanvas.fit());
  }

  // MARK: Data panel (under the canvas): the table that fills the labels

  /** Without numbering the table decides: one row is the same text on every label, more rows are a list. */
  const fitMode = (d: Doc) => {
    if (d.batch.mode !== 'numbered') d.batch.mode = (d.data?.rows.length ?? 0) > 1 ? 'list' : 'same';
  };

  function dataTool(iconName: string, label: string, run: () => unknown, className: string): HTMLButtonElement {
    const b = tool(iconName, label, run, label);
    b.classList.add(className);
    return b;
  }

  function rebuildData() {
    const mode = doc.batch.mode;
    const data = doc.data;
    const paste = el('textarea', { rows: 4, className: 'lbl-paste', placeholder: t('lbl.pastePlaceholder'), aria: { label: t('lbl.paste') } });
    let firstHeaders = true;
    const pasteBox = el('div', { className: 'lbl-paste-box', hidden: true }, paste,
      el('div', { className: 'lbl-row-actions' }, check(true, t('lbl.firstLineHeaders'), (v) => { firstHeaders = v; }),
        actionButton(t('lbl.usePaste'), async () => {
          if (!paste.value.trim()) return;
          await setTable(await api<Table>('import', { text: paste.value, header: firstHeaders }));
        }, { icon: 'check', className: 'primary lbl-use-paste' })));
    const pasteToggle = dataTool('paste', t('lbl.paste'), () => {
      pasteBox.hidden = !pasteBox.hidden;
      if (!pasteBox.hidden) paste.focus();
    }, 'lbl-paste-toggle');
    const openTable = dataTool('folder', t('lbl.openTable'), () => tableInput.click(), 'lbl-open-table');
    const addColumn = dataTool('insertColumn', t('lbl.addColumn'), () => edit((d) => {
      const tbl = d.data ?? (d.data = { headers: [], rows: [[]], rowNumbers: [] });
      let n = tbl.headers.length + 1;
      while (tbl.headers.includes(t('lbl.column', { n }))) n += 1;
      tbl.headers.push(t('lbl.column', { n }));
      if (!tbl.rows.length) tbl.rows.push([]);
      tbl.rows.forEach((r) => r.push(''));
    }), 'lbl-add-column');
    const numbering = dataTool('numberedList', t('lbl.numbering'), () => edit((d) => {
      d.batch.mode = d.batch.mode === 'numbered' ? 'same' : 'numbered';
      fitMode(d);
      current = 0;
    }), 'lbl-numbering');
    numbering.setAttribute('aria-pressed', String(mode === 'numbered'));

    // How many: copies of the one row, copies per row (or from a column), or how many numbers.
    const amount: Child[] = [];
    if (mode === 'numbered') {
      amount.push(row(t('lbl.count'), serialField(t('lbl.count'), doc.batch.count, 1, 5000, (d, n) => { d.batch.count = n; }, 'lbl-count')));
    } else if (mode === 'list' && data) {
      const copies = choice(doc.batch.copiesColumn && data.headers.includes(doc.batch.copiesColumn) ? doc.batch.copiesColumn : '', t('lbl.copies'),
        [{ value: '', label: t('lbl.copiesSame') }, ...data.headers.map((h) => ({ value: h, label: t('lbl.copiesFrom', { column: h }) }))],
        (value) => edit((d) => { d.batch.copiesColumn = value || undefined; }), 'lbl-copies-column');
      amount.push(row(t('lbl.copies'), copies));
      if (!doc.batch.copiesColumn) amount.push(copiesField());
      const rows = textField(doc.batch.rows ?? '', t('lbl.rowsToPrint'), (value) => edit((d) => { d.batch.rows = value.trim() || undefined; },
        { key: 'rows', delay: 220, rebuild: false }), 'lbl-rows');
      rows.placeholder = t('lbl.rowsAll');
      amount.push(row(t('lbl.rowsToPrint'), rows));
    } else {
      if (doc.output.target === 'sheet') amount.push(check(doc.batch.fillSheet, t('lbl.fillSheet'), (v) => edit((d) => { d.batch.fillSheet = v; }), 'lbl-fill-sheet'));
      if (!doc.batch.fillSheet || doc.output.target === 'roll') amount.push(copiesField());
    }

    // Stickers already peeled off the first sheet: printing starts after them.
    if (doc.output.target === 'sheet') {
      const skip = num({ value: doc.output.used?.length ?? 0, min: 0, max: 500, label: t('lbl.skip'),
        onChange: (n) => edit((d) => { d.output.used = Array.from({ length: n }, (_, i) => i); }, { rebuild: false }) });
      skip.querySelector('input')!.classList.add('lbl-skip');
      amount.push(row(t('lbl.skip'), skip, { hint: t('lbl.skipHint') }));
    }
    const head = el('div', { className: 'lbl-data-head' },
      el('span', { className: 'lbl-data-title', textContent: t('lbl.data') }), dataSummary,
      el('span', { className: 'lbl-data-gap' }),
      el('span', { className: 'tool-group' }, pasteToggle, openTable),
      el('span', { className: 'tool-group' }, addColumn, numbering),
      el('span', { className: 'lbl-amount' }, ...present(amount)));
    const parts: Child[] = [head, pasteBox];
    if (mode === 'numbered') parts.push(serialRow());
    if (data?.source) parts.push(el('p', { className: 'lbl-note', textContent: t('lbl.source', { source: data.source }) }));
    if (data?.headers.length) parts.push(tableView(data));
    else parts.push(el('p', { className: 'lbl-note lbl-data-empty', textContent: t('lbl.dataEmpty') }));
    dataPanel.replaceChildren(...present(parts));
    markTableRows();
  }

  /** The table: coloured column names (the same colours mark them on the label), cells as written, one row per label. */
  function tableView(data: Table): HTMLElement {
    const table = el('table', { className: 'lbl-table' });
    const head = el('tr', {}, el('th', { className: 'lbl-rownum', textContent: '#' }),
      ...data.headers.map((h) => {
        const dot = el('span', { className: 'lbl-dot' });
        dot.style.background = columnColour(h);
        return el('th', { dir: 'auto' }, dot, el('span', { textContent: h }));
      }), el('th', { className: 'lbl-row-tools' }));
    const tbody = el('tbody');
    data.rows.slice(0, MAX_TABLE_ROWS).forEach((cells, r) => {
      const tr = el('tr', { dataset: { row: String(r) } }, el('td', { className: 'lbl-rownum', textContent: String(data.rowNumbers?.[r] ?? r + 1) }));
      cells.forEach((value, c) => {
        const input = el('input', { value, dir: 'auto', aria: { label: `${data.headers[c]} ${r + 1}` } });
        input.addEventListener('input', () => edit((d) => {
          const tbl = d.data ?? (d.data = clone(data));
          tbl.rows[r][c] = input.value;
        }, { key: `cell-${r}-${c}`, delay: 220, rebuild: false }));
        input.addEventListener('focus', () => {
          const label = firstLabelOfRow(r);
          if (label !== null && label !== current) selectLabel(label);
        });
        tr.append(el('td', {}, input));
      });
      const remove = el('button', { type: 'button', className: 'tool', title: t('lbl.deleteRow'), aria: { label: t('lbl.deleteRow') } }, icon('close', 'icon small'));
      remove.addEventListener('click', () => edit((d) => {
        const tbl = d.data!;
        tbl.rows.splice(r, 1);
        tbl.rowNumbers?.splice(r, 1);
        if (!tbl.rows.length) tbl.rows.push(tbl.headers.map(() => ''));
        if (tbl.rowNumbers && tbl.rowNumbers.length !== tbl.rows.length) tbl.rowNumbers = [];
        fitMode(d);
      }));
      remove.hidden = data.rows.length < 2;
      tr.append(el('td', { className: 'lbl-row-tools' }, remove));
      tbody.append(tr);
    });
    table.append(el('thead', {}, head), tbody);
    const addRow = actionButton(t('lbl.addRow'), async () => {
      await edit((d) => {
        const tbl = d.data ?? (d.data = clone(data));
        tbl.rows.push(tbl.headers.map(() => ''));
        if (tbl.rowNumbers?.length) tbl.rowNumbers.push(Math.max(...tbl.rowNumbers) + 1);
        fitMode(d);
      });
      dataPanel.querySelector<HTMLInputElement>('tbody tr:last-child input')?.focus();
    }, { icon: 'plus', className: 'lbl-add-row' });
    return el('div', { className: 'lbl-table-wrap' }, table,
      data.rows.length > MAX_TABLE_ROWS ? el('p', { className: 'lbl-note', textContent: t('lbl.rowsHidden', { shown: count(MAX_TABLE_ROWS), count: count(data.rows.length) }) }) : null,
      doc.batch.mode === 'numbered' ? null : addRow);
  }

  function copiesField(): HTMLElement {
    const field = num({ value: doc.batch.copies, min: 1, max: 1000, label: t('lbl.copies'),
      onChange: (n) => edit((d) => { d.batch.copies = n; }, { rebuild: false }) });
    field.querySelector('input')!.classList.add('lbl-copies');
    return row(t('lbl.copies'), field);
  }

  function serialField(label: string, v: number, min: number, max: number, apply: (d: Doc, n: number) => void, className = '') {
    const field = num({ value: v, min, max, label, onChange: (n) => edit((d) => apply(d, n)) });
    if (className) field.querySelector('input')!.classList.add(className);
    return field;
  }

  function firstLabelOfRow(r: number): number | null {
    if (preview) {
      const slot = preview.rows.indexOf(r);
      if (slot >= 0) return preview.slots[slot];
    }
    return null;
  }

  async function setTable(table: Table) {
    await edit((d) => {
      d.data = table;
      d.batch.mode = 'list';
      fitMode(d);
      if (d.batch.copiesColumn && !table.headers.includes(d.batch.copiesColumn)) d.batch.copiesColumn = undefined;
    });
    current = 0;
    page = 0;
    showData(true);
    rebuildPanels(true);
    notify(t('lbl.imported', { count: count(table.rows.length) }));
    await changed(0);
  }

  /** Numbering: the number's text around it, where it starts and steps, and an example of the result. */
  function serialRow(): HTMLElement {
    const s = doc.batch.serial;
    const value = (i: number) => `${s.prefix}${String(s.start + i * s.step).padStart(s.digits, '0')}${s.suffix}`;
    const usesSerial = doc.elements.some((e) => /\{\s*serial\s*\}/i.test(e.content ?? ''));
    const dot = el('span', { className: 'lbl-dot' });
    dot.style.background = columnColour('serial');
    return el('div', { className: 'lbl-serial' }, dot,
      row(t('lbl.prefix'), textField(s.prefix, t('lbl.prefix'), (v) => edit((d) => { d.batch.serial.prefix = v; }, { key: 'prefix', delay: 220 }), 'lbl-prefix')),
      row(t('lbl.start'), serialField(t('lbl.start'), s.start, 0, Number.MAX_SAFE_INTEGER, (d, n) => { d.batch.serial.start = n; })),
      row(t('lbl.step'), serialField(t('lbl.step'), s.step, 1, 1_000_000, (d, n) => { d.batch.serial.step = n; })),
      row(t('lbl.digits'), serialField(t('lbl.digits'), s.digits, 0, 32, (d, n) => { d.batch.serial.digits = n; })),
      row(t('lbl.suffix'), textField(s.suffix, t('lbl.suffix'), (v) => edit((d) => { d.batch.serial.suffix = v; }, { key: 'suffix', delay: 220 }))),
      el('span', { className: 'lbl-serial-example', textContent: t('lbl.serialExample', { first: value(0), second: value(1), last: value(Math.max(doc.batch.count - 1, 0)) }) }),
      usesSerial ? null : actionButton(t('lbl.addSerial'), () => addElement('text', '{serial}'), { icon: 'plus' }));
  }

  /** Where the labels go: the sheet to buy (with analogs) or the label printer. */
  function outputSection(): HTMLElement {
    if (doc.output.target === 'roll') {
      const printer = cat.printers.find((p) => p.id === doc.output.printer) ?? cat.printers[0];
      const brother = printer?.language === 'brother-raster';
      printerSelect.value = doc.output.printer;
      return section(t('lbl.printer'), [
        row(t('lbl.printer'), printerSelect),
        brother ? row(t('lbl.media'), choice(BROTHER_MEDIA.includes(doc.output.media ?? '') ? doc.output.media! : BROTHER_MEDIA[0], t('lbl.media'),
          BROTHER_MEDIA.map((m) => ({ value: m, label: m })), (value) => edit((d) => { d.output.media = value; }), 'lbl-media'), { wide: true }) : null,
        row(t('lbl.rollGap'), num({ value: doc.output.rollGap, min: 0, max: 50, step: 0.5, unit: t('lbl.mm'), label: t('lbl.rollGap'),
          onChange: (n) => edit((d) => { d.output.rollGap = n; }) }), { wide: true }),
        el('p', { className: 'lbl-note', textContent: t('lbl.labelSize', { size: size(doc.label.width, doc.label.height) }) }),
        row(t('lbl.dither'), segmented<'off' | 'on'>({ value: doc.output.dither ? 'on' : 'off', label: t('lbl.dither'), items: [
          { value: 'off', label: t('lbl.ditherThreshold') }, { value: 'on', label: t('lbl.ditherDots') }],
        onChange: (v) => edit((d) => { d.output.dither = v === 'on' || undefined; }) }), { wide: true, hint: t('lbl.ditherNote') }),
      ]);
    }
    const info = el('div', { className: 'lbl-stock-info' });
    if (doc.output.stock === 'custom') info.append(el('p', {}, el('strong', { textContent: t('lbl.customSheet') }), ' ', size(doc.label.width, doc.label.height)));
    else stockInfo(doc.output.stock).then(({ stock, analogs }) => info.replaceChildren(
      el('p', { className: 'lbl-stock-title' }, el('strong', { textContent: packName(stock.name) })),
      el('p', { className: 'lbl-note', textContent: t('lbl.perSheet', { count: count(stock.columns * stock.rows), size: size(stock.width, stock.height) }) }),
      ...present([analogs.length ? el('p', { className: 'lbl-note', textContent: t('lbl.alsoFits', { list: analogs.slice(0, 6).map((a) => packName(a.name)).join(', ') }) }) : null])),
    (error) => info.replaceChildren(el('p', { className: 'lbl-note warning', textContent: message(error) })));
    return section(t('lbl.sheet'), [info, actionButton(t('lbl.changeSheet'), chooseSheet, { icon: 'sheet', className: 'lbl-change-sheet' })]);
  }

  /** Shows the rows' problems in the table and the current row. */
  function markTableRows() {
    const byRow = new Map<number, Problem[]>();
    for (const p of report?.problems ?? []) if (p.tableRow !== undefined) byRow.set(p.tableRow, [...(byRow.get(p.tableRow) ?? []), p]);
    dataPanel.querySelectorAll<HTMLTableRowElement>('tbody tr[data-row]').forEach((tr) => {
      const r = Number(tr.dataset.row);
      const problems = byRow.get(r);
      tr.classList.toggle('problem', !!problems);
      tr.title = problems ? problems.map((p) => p.message).join('\n') : '';
      tr.classList.toggle('current', labelRow(current) === r);
    });
  }

  // MARK: Sheet chooser and print dialogs

  async function fitStock(s: StockRow) {
    // A template takes its best layout for the new sheet; other labels are scaled.
    let next: Doc | null = null;
    if (template) {
      const found = await api<{ variants: Variant[] }>('variants', { id: template, lang: lang(), stock: s.id }).catch(() => ({ variants: [] }));
      if (found.variants.length) next = found.variants[0].document;
    }
    await edit((d) => {
      if (next) {
        d.label = next.label;
        d.elements = next.elements;
        d.output.stock = s.id;
        d.output.target = 'sheet';
        d.output.used = [];
      } else fitToStock(d, s);
    });
    variants = null;
    page = 0;
    selected = [];
    rebuildPanels(true);
  }

  function chooseSheet() {
    const search = el('input', { type: 'search', placeholder: t('lbl.searchPlaceholder'), aria: { label: t('lbl.searchPlaceholder') } });
    const results = el('div', { className: 'lbl-stock-results' });
    const dialog = modalDialog(t('lbl.changeSheet'), 'lbl-sheet-dialog', el('label', { className: 'search-field' }, icon('search'), search), results);
    let mine = 0;
    search.addEventListener('input', async () => {
      const id = ++mine;
      const query = search.value.trim();
      const found = query ? await api<StockRow[]>('stocks', { query }).catch(() => []) : [];
      if (id !== mine) return;
      results.replaceChildren(...found.slice(0, 10).map((s) => stockRow(s, async () => { await fitStock(s); dialog.close(); })),
        ...(query && !found.length ? [el('p', { className: 'muted lbl-empty', textContent: t('lbl.noSheets', { query }) })] : []));
    });
    search.focus();
  }

  async function sheetPdf(test: boolean) {
    const data = await api<string>('sheetPdf', { document: doc, test });
    download(base64Bytes(data), test ? `${fileStem()}-${t('lbl.testFile')}.pdf` : `${fileStem()}.pdf`, 'application/pdf');
  }

  async function printerFile() {
    const { data, extension } = await api<{ data: string; extension: string }>('printerFile', { document: doc });
    download(base64Bytes(data), `${fileStem()}.${extension}`, 'application/octet-stream');
  }

  async function rollPdf() {
    const data = await api<string>('rollPdf', { document: doc });
    download(base64Bytes(data), `${fileStem()}-roll.pdf`, 'application/pdf');
  }

  async function exportLabel(format: 'png' | 'pdf') {
    const data = await api<string>(format === 'png' ? 'labelPng' : 'labelPdf', { document: doc, index: current, dpi: 300 });
    download(base64Bytes(data), `${fileStem()}-${current + 1}.${format}`, format === 'png' ? 'image/png' : 'application/pdf');
  }

  /** Print: the test sheet and the nudges for this printer, then the PDF; or the label printer's file. */
  function printDialog() {
    if (doc.output.target === 'roll') {
      modalDialog(t('lbl.printTitle'), 'lbl-print-dialog',
        el('p', { className: 'muted', textContent: t('lbl.printerFileNote') }),
        el('div', { className: 'lbl-dialog-actions' },
          actionButton(t('lbl.rollPdf'), rollPdf, { icon: 'download', className: 'lbl-roll-pdf' }),
          actionButton(t('lbl.printerFile'), printerFile, { icon: 'download', className: 'primary lbl-printer-file' })));
      return;
    }
    const cal = doc.output.calibration;
    const readout = el('span', { className: 'lbl-offset', role: 'status' });
    const showOffset = () => {
      const sign = (v: number) => (v > 0 ? '+' : '') + mm(v);
      readout.textContent = t('lbl.offset', { x: sign(cal.offsetX), y: sign(cal.offsetY) });
    };
    const nudge = (dx: number, dy: number) => {
      const x = Math.max(-10, Math.min(10, round2(cal.offsetX + dx)));
      const y = Math.max(-10, Math.min(10, round2(cal.offsetY + dy)));
      edit((d) => { d.output.calibration.offsetX = x; d.output.calibration.offsetY = y; }, { key: 'nudge', rebuild: false });
      Object.assign(cal, doc.output.calibration);
      saveCalibration({ offsetX: x, offsetY: y });
      showOffset();
    };
    const arrow = (name: string, label: string, dx: number, dy: number) => {
      const b = el('button', { type: 'button', className: `tool lbl-nudge ${name}`, title: label, aria: { label } }, icon(name));
      b.addEventListener('click', () => nudge(dx, dy));
      return b;
    };
    showOffset();
    modalDialog(t('lbl.printTitle'), 'lbl-print-dialog',
      el('ol', { className: 'lbl-print-steps' },
        el('li', {}, el('p', { textContent: t('lbl.stepTest') }), actionButton(t('lbl.testSheet'), () => sheetPdf(true), { icon: 'print', className: 'lbl-test' })),
        el('li', {}, el('p', { textContent: t('lbl.stepHold') }),
          el('div', { className: 'lbl-nudge-row' },
            el('div', { className: 'lbl-nudges' },
              el('span'), arrow('up', t('lbl.nudgeUp'), 0, -NUDGE), el('span'),
              arrow('prev', t('lbl.nudgeLeft'), -NUDGE, 0), el('span'), arrow('next', t('lbl.nudgeRight'), NUDGE, 0),
              el('span'), arrow('down', t('lbl.nudgeDown'), 0, NUDGE), el('span')),
            el('div', { className: 'lbl-offset-box' }, readout, actionButton(t('lbl.reset'), () => nudge(-cal.offsetX, -cal.offsetY), { className: 'lbl-reset' })))),
        el('li', {}, el('p', { textContent: t('lbl.stepSave') }), actionButton(t('lbl.savePdf'), () => sheetPdf(false), { icon: 'download', className: 'primary lbl-pdf' }))));
  }

  // MARK: Elements

  const kindName = (e: Element) => t(`lbl.kind.${e.type}`);
  const elementTitle = (e: Element): string => {
    if (e.name) return e.name;
    if (e.type === 'mark') return cat.marks.find((m) => m.id === e.symbol)?.name ?? kindName(e);
    if (e.type === 'code') return `${cat.formats.find((f) => f.id === e.format)?.name ?? kindName(e)}${e.content ? ': ' + e.content : ''}`;
    if (e.type === 'text') return e.content?.replace(/\s+/g, ' ').trim() || kindName(e);
    return kindName(e);
  };

  function newId(): string {
    let n = doc.elements.length + 1;
    while (doc.elements.some((e) => e.id === `e${n}`)) n += 1;
    return `e${n}`;
  }

  async function addElement(kind: 'text' | 'code' | 'mark' | 'image' | 'icon' | ShapeTool, content?: string, extra: Partial<Element> = {}) {
    const W = doc.label.width;
    const H = doc.label.height;
    const m = Math.min(3, W * 0.08, H * 0.08);
    const firstColumn = headers()[0];
    const side = round2(Math.min(W, H) * 0.5);
    const centred = (w: number, h: number) => ({ x: round2((W - w) / 2), y: round2((H - h) / 2), width: round2(w), height: round2(h) });
    let e: Element;
    if (kind === 'text') {
      const h = round2(Math.min(10, H - 2 * m));
      e = { id: newId(), type: 'text', x: m, y: round2(Math.min(H - h - m, H / 2 - h / 2)), width: round2(W - 2 * m), height: h,
        content: content ?? (firstColumn ? `{${firstColumn}}` : t('lbl.newText')), size: 10, minSize: 6, align: 'left', valign: 'middle', wrap: true };
    } else if (kind === 'code') {
      e = { id: newId(), type: 'code', x: m, y: m, width: side, height: side, format: 'qr', content: firstColumn ? `{${firstColumn}}` : 'https://off42.cc', caption: true };
    } else if (kind === 'mark') {
      const s = round2(Math.min(W, H) * 0.35);
      e = { id: newId(), type: 'mark', x: round2(W - s - m), y: round2(H - s - m), width: s, height: s, symbol: cat.marks.find((x) => x.id === 'fragile')?.id ?? cat.marks[0].id };
    } else if (kind === 'image') {
      e = { id: newId(), type: 'image', ...centred(side, side) };
    } else if (kind === 'icon') {
      const s = round2(Math.min(W, H) * 0.4);
      e = { id: newId(), type: 'icon', ...centred(s, s), icon: 'star', weight: 2 };
    } else if (kind === 'line') {
      e = { id: newId(), type: 'line', x: m, y: round2(H / 2), width: round2(W - 2 * m), height: 0, stroke: 0.4 };
    } else if (kind === 'rect') {
      e = { id: newId(), type: 'rect', x: 1, y: 1, width: round2(W - 2), height: round2(H - 2), stroke: 0.4, fill: false, radius: doc.label.shape === 'rectangle' ? 1 : 0 };
    } else if (kind === 'ellipse') {
      e = { id: newId(), type: 'ellipse', ...centred(side, side), stroke: 0, fill: false, style: { fill: { type: 'solid', color: '#2f6bff' } } };
    } else if (kind === 'polygon') {
      e = { id: newId(), type: 'polygon', ...centred(side, side), sides: 6, style: { fill: { type: 'solid', color: '#6b8f71' } } };
    } else if (kind === 'star') {
      e = { id: newId(), type: 'star', ...centred(side, side), points: 5, inner: 0.5, style: { fill: { type: 'solid', color: '#ffc93c' } } };
    } else if (kind === 'seal') {
      e = { id: newId(), type: 'star', ...centred(side, side), points: 24, inner: 0.82, style: { fill: { type: 'solid', color: '#c8553d' } } };
    } else if (kind === 'scallop') {
      e = { id: newId(), type: 'scallop', ...centred(side, side), bumps: 18, depth: 0.08, style: { fill: { type: 'solid', color: '#ff5c8a' } } };
    } else {
      const th = Math.max(2, Math.min(H * 0.5, H - 2));
      e = { id: newId(), type: 'tag', ...centred(Math.min(W * 0.6, W - 2), th), notch: round2(th / 3), hole: round2(th / 5),
        style: { fill: { type: 'solid', color: '#f1e2c4' } } };
    }
    Object.assign(e, extra);
    // Selected before the edit so the panels and layer list built by it already show the new element.
    selected = [e.id];
    await edit((d) => { d.elements.push(e); });
    select([e.id]);
  }

  async function addPicture(file: File, replace?: string) {
    const mime = file.type === 'image/jpeg' || /\.jpe?g$/i.test(file.name) ? 'image/jpeg' : file.type === 'image/svg+xml' || /\.svg$/i.test(file.name) ? 'image/svg+xml' : 'image/png';
    const data = bytesBase64(new Uint8Array(await file.arrayBuffer()));
    const target = replace ? element(replace) : undefined;
    if (target?.type === 'image') await edit(() => { target.mime = mime; target.data = data; });
    else await addElement('image', undefined, { mime, data });
  }

  const pictureInput = el('input', { type: 'file', className: 'visually-hidden', tabIndex: -1, accept: '.png,.jpg,.jpeg,.svg' });
  const tableInput = el('input', { type: 'file', className: 'visually-hidden', tabIndex: -1, accept: '.csv,.tsv,.txt,.xlsx,.xls,.ods' });
  pictureInput.addEventListener('change', () => attempt(async () => {
    const file = pictureInput.files?.[0];
    const replace = pictureInput.dataset.replace;
    pictureInput.value = '';
    delete pictureInput.dataset.replace;
    if (file) await addPicture(file, replace);
  }));
  tableInput.addEventListener('change', () => attempt(async () => {
    const file = tableInput.files?.[0];
    tableInput.value = '';
    if (!file) return;
    const data = bytesBase64(new Uint8Array(await file.arrayBuffer()));
    await setTable(await api<Table>('import', { name: file.name, data, header: true }));
  }));
  body.append(pictureInput, tableInput);

  /** The icon library: search by name (both languages) and by home scenario. */
  function chooseIcon(target?: Element) {
    const search = el('input', { type: 'search', placeholder: t('lbl.iconSearch'), aria: { label: t('lbl.iconSearch') } });
    const category = choice('', t('lbl.iconSet'), [{ value: '', label: t('lbl.iconAll') }, ...cat.iconCategories.map((c) => ({ value: c.id, label: c.name }))],
      () => list(), 'lbl-icon-set');
    const grid = el('div', { className: 'lbl-icon-grid' });
    const dialog = modalDialog(t('lbl.chooseIcon'), 'lbl-icon-dialog', el('div', { className: 'lbl-icon-bar' },
      el('label', { className: 'search-field' }, icon('search'), search), category), grid);
    let mine = 0;
    const list = async () => {
      const id = ++mine;
      const found = await api<IconInfo[]>('icons', { query: search.value.trim(), category: category.value, lang: lang() });
      if (id !== mine) return;
      grid.replaceChildren(...found.slice(0, 120).map((info) => {
        const b = el('button', { type: 'button', className: 'lbl-icon', title: info.name, aria: { label: info.name }, dataset: { icon: info.id } });
        api<string>('iconSvg', { id: info.id, color: '#3c4043' }).then((svg) => b.append(svgImage(svg, '')), () => b.append(icon('warn')));
        b.addEventListener('click', () => attempt(async () => {
          dialog.close();
          if (target) await edit((d) => { const e = d.elements.find((x) => x.id === target.id); if (e) { e.icon = info.id; e.name = info.name; } });
          else await addElement('icon', undefined, { icon: info.id, name: info.name });
        }));
        return b;
      }));
      if (!found.length) grid.append(el('p', { className: 'muted lbl-empty', textContent: t('lbl.noIcons') }));
    };
    let timer: ReturnType<typeof setTimeout> | undefined;
    search.addEventListener('input', () => { clearTimeout(timer); timer = setTimeout(list, 150); });
    list();
    search.focus();
  }

  const shapeItems = (): MenuItem[] => SHAPES.map((s) => ({ label: t(`lbl.shape.${s}`), icon: s === 'line' ? 'line' : s === 'ellipse' || s === 'scallop' ? 'ellipse' : 'frame',
    actionId: `insert_${s}`, run: () => addElement(s) }));
  const insertItems = (): MenuItem[] => [
    { label: t('lbl.addText'), icon: 'text', actionId: 'insert_text', run: () => addElement('text') },
    { label: t('lbl.addCode'), icon: 'qr', actionId: 'insert_code', run: () => addElement('code') },
    { label: t('lbl.addShape'), icon: 'frame', submenu: shapeItems },
    { label: t('lbl.addIcon'), icon: 'labels', run: () => chooseIcon() },
    { label: t('lbl.addPicture'), icon: 'picture', run: () => pictureInput.click() },
    { label: t('lbl.addMark'), icon: 'mark', actionId: 'insert_mark', run: () => addElement('mark') },
  ];

  async function arrange(order: 'front' | 'forward' | 'backward' | 'back') {
    const result = await api<{ changed: boolean; document: Doc }>('arrange', { document: doc, ids: selected, order });
    if (result.changed) await edit((d) => { d.elements = result.document.elements; });
  }
  async function groupCommand(name: 'group' | 'ungroup') {
    const result = await api<{ changed: boolean; document: Doc }>(name, { document: doc, ids: selected });
    if (result.changed) await edit((d) => { d.elements = result.document.elements; });
    else if (name === 'group') notify(t('lbl.groupHint'));
  }
  async function duplicate() {
    const copies = selection().map((e) => ({ ...clone(e), id: '', x: round2(e.x + 2), y: round2(e.y + 2) }));
    if (!copies.length) return;
    const ids: string[] = [];
    await edit((d) => {
      const group = `g${Date.now().toString(36)}`;
      const grouped = new Set(copies.map((c) => c.group).filter(Boolean));
      for (const c of copies) {
        c.id = newId();
        if (c.group) c.group = grouped.size ? `${c.group}-${group}` : c.group;
        d.elements.push(c);
        ids.push(c.id);
      }
    });
    select(ids);
  }
  async function applyPalette(id: string) {
    const next = await api<Doc>('applyPalette', { document: doc, palette: id, fonts: true });
    await edit((d) => { d.elements = next.elements; });
  }
  async function applyVariant(v: Variant) {
    await edit((d) => {
      d.label = v.document.label;
      d.elements = v.document.elements;
    });
    selected = [];
    rebuildPanels(true);
  }

  // MARK: Inspector (right): the label, then the selection's settings or the design's

  /** Changes the selected elements in one Undo step (`key` merges typing). */
  const set = (mutate: (e: Element) => void, key?: string, rebuild = false) =>
    edit((d) => { for (const id of selected) { const e = d.elements.find((x) => x.id === id); if (e) mutate(e); } },
      { key: key ? `${key}-${selected.join(',')}` : undefined, delay: key ? 200 : 0, rebuild });

  function rebuildPanels(all = false) {
    if (all) rebuildData();
    const items = selection();
    const parts: HTMLElement[] = [];
    if (view === 'sheet') parts.push(...printSections());
    else {
      if (items.length === 1) parts.push(...elementSections(items[0]));
      else if (items.length > 1) parts.push(section(t('lbl.selectionCount', { count: count(items.length) }), [arrangeActions(true)]));
      else parts.push(...designSections());
      parts.push(layersSection());
    }
    editPanels.replaceChildren(...parts);
    syncLayers();
    updateTools();
  }

  function contentRows(e: Element): Child[] {
    const content = el('textarea', { rows: e.type === 'text' ? 3 : 2, value: e.content ?? '', className: 'lbl-content', dir: 'auto',
      aria: { label: e.type === 'text' ? t('lbl.text') : t('lbl.codeContent') } });
    content.addEventListener('input', () => {
      set((x) => { x.content = content.value; }, 'content');
      editPanels.querySelector<HTMLElement>(`.lbl-layer[data-element="${e.id}"] .lbl-layer-name`)?.replaceChildren(elementTitle(e));
    });
    const names = [...headers(), ...(doc.batch.mode === 'numbered' ? ['serial'] : [])];
    const chips = names.length ? el('div', { className: 'lbl-columns' }, el('span', { className: 'kit-label', textContent: t('lbl.insertColumn') }),
      ...names.map((name) => {
        const chip = el('button', { type: 'button', className: 'lbl-chip', textContent: name, dataset: { column: name }, dir: 'auto' });
        chip.addEventListener('click', () => {
          const start = content.selectionStart ?? content.value.length;
          content.setRangeText(`{${name}}`, start, content.selectionEnd ?? start, 'end');
          content.dispatchEvent(new Event('input'));
          content.focus();
        });
        return chip;
      })) : null;
    return [content, chips];
  }

  function elementSections(e: Element): HTMLElement[] {
    const out: HTMLElement[] = [];
    if (e.type === 'text') {
      const fontOptions = cat.fonts.map((f) => ({ value: f.id, label: f.name, group: t(`lbl.fontGroup.${f.category}`) }));
      out.push(section(t('lbl.text'), [...contentRows(e),
        row(t('lbl.font'), choice(e.font || 'noto-sans', t('lbl.font'), fontOptions, (v) => set((x) => { x.font = v === 'noto-sans' ? undefined : v; }), 'lbl-font')),
        row(t('lbl.fontSize'), pair(
          num({ value: e.size ?? 10, min: 4, max: 200, step: 0.5, unit: t('lbl.pt'), label: t('lbl.fontSize'),
            onChange: (n) => set((x) => { x.size = n; x.minSize = Math.min(x.minSize ?? 6, n); }) }),
          check(!!e.bold, t('lbl.bold'), (v) => set((x) => { x.bold = v || undefined; })))),
        row(t('lbl.align'), segmented({ value: e.align ?? 'left', label: t('lbl.align'), items: [
          { value: 'left', label: t('lbl.align.left'), icon: 'alignLeft' }, { value: 'center', label: t('lbl.align.center'), icon: 'alignCenter' },
          { value: 'right', label: t('lbl.align.right'), icon: 'alignRight' }], onChange: (v) => set((x) => { x.align = v; }) })),
        row(t('lbl.valign'), segmented({ value: e.valign ?? 'top', label: t('lbl.valign'), items: [
          { value: 'top', label: t('lbl.valign.top'), icon: 'valignTop' }, { value: 'middle', label: t('lbl.valign.middle'), icon: 'valignMiddle' },
          { value: 'bottom', label: t('lbl.valign.bottom'), icon: 'valignBottom' }], onChange: (v) => set((x) => { x.valign = v; }) })),
        row(t('lbl.colour'), colorWell({ label: t('lbl.colour'), value: e.style?.fill?.type === 'solid' ? e.style.fill.color : '#000000',
          onChange: (c) => set((x) => { x.style = { ...x.style, fill: { type: 'solid', color: c ?? '#000000' } }; }) })),
      ]));
      out.push(section(t('lbl.typeDetails'), [
        row(t('lbl.tracking'), num({ value: e.tracking ?? 0, min: -100, max: 800, step: 10, label: t('lbl.tracking'),
          onChange: (n) => set((x) => { x.tracking = n || undefined; }) })),
        row(t('lbl.lineHeight'), num({ value: e.lineHeight ?? 1.2, min: 0.7, max: 3, step: 0.05, label: t('lbl.lineHeight'),
          onChange: (n) => set((x) => { x.lineHeight = n === 1.2 ? undefined : n; }) })),
        row(t('lbl.arc'), num({ value: e.arc ?? 0, min: -500, max: 500, step: 1, unit: t('lbl.mm'), label: t('lbl.arc'),
          onChange: (n) => set((x) => { x.arc = n || undefined; }) }), { hint: t('lbl.arcHint') }),
        check(!!e.caps, t('lbl.caps'), (v) => set((x) => { x.caps = v || undefined; })),
        check(e.wrap !== false, t('lbl.wrap'), (v) => set((x) => { x.wrap = v; })),
      ], { collapsed: !e.tracking && !e.arc && !e.caps && e.lineHeight === undefined }));
    } else if (e.type === 'code') {
      const linear = !!cat.formats.find((f) => f.id === e.format)?.linear;
      out.push(section(t('lbl.kind.code'), [...contentRows(e),
        row(t('lbl.codeType'), choice(e.format ?? 'qr', t('lbl.codeType'), cat.formats.map((f) => ({ value: f.id, label: f.name })),
          (v) => set((x) => { x.format = v; }, undefined, true), 'lbl-format')),
        linear ? check(e.caption !== false, t('lbl.caption'), (v) => set((x) => { x.caption = v; })) : null,
      ].filter(Boolean) as HTMLElement[]));
    } else if (e.type === 'mark') {
      out.push(section(t('lbl.kind.mark'), [
        row(t('lbl.kind.mark'), choice(e.symbol ?? '', t('lbl.kind.mark'), cat.marks.map((m) => ({ value: m.id, label: m.name, group: m.category })),
          (v) => set((x) => { x.symbol = v; }, undefined, true), 'lbl-symbol')),
        el('p', { className: 'lbl-note', textContent: t('lbl.markNote') })]));
    } else if (e.type === 'image') {
      out.push(section(t('lbl.kind.image'), [actionButton(t('lbl.replacePicture'), () => {
        pictureInput.dataset.replace = e.id;
        pictureInput.click();
      }, { icon: 'picture' })]));
    } else if (e.type === 'icon') {
      out.push(section(t('lbl.kind.icon'), [
        actionButton(t('lbl.replaceIcon'), () => chooseIcon(e), { icon: 'labels' }),
        row(t('lbl.colour'), colorWell({ label: t('lbl.colour'), value: e.style?.stroke?.color ?? '#000000',
          onChange: (c) => set((x) => { x.style = { ...x.style, stroke: { ...x.style?.stroke, color: c ?? '#000000' } }; }) })),
        row(t('lbl.weight'), num({ value: e.weight ?? 2, min: 0.5, max: 4, step: 0.25, label: t('lbl.weight'), onChange: (n) => set((x) => { x.weight = n; }) })),
      ]));
    } else {
      out.push(section(t(`lbl.kind.${e.type}`), [...shapeRows(e)]));
    }
    if (isShape(e)) out.push(fillSection(e));
    if (hasOutline(e)) out.push(outlineSection(e));
    out.push(section(t('lbl.appearance'), [
      row(t('lbl.opacity'), slider({ value: Math.round((e.style?.opacity ?? 1) * 100), min: 0, max: 100, step: 5, label: t('lbl.opacity'),
        format: (v) => `${v} %`, onChange: (v) => set((x) => { x.style = { ...x.style, opacity: v >= 100 ? undefined : v / 100 }; }) })),
      row(t('lbl.blend'), segmented({ value: e.style?.blend ?? 'normal', label: t('lbl.blend'), items: [
        { value: 'normal', label: t('lbl.blendNormal') }, { value: 'multiply', label: t('lbl.blendMultiply') }],
      onChange: (v) => set((x) => { x.style = { ...x.style, blend: v === 'normal' ? undefined : v }; }) })),
    ], { collapsed: !e.style?.opacity && !e.style?.blend }));
    out.push(section(t('lbl.position'), [
      pair(numberField({ value: e.x, step: 0.5, label: 'X', unit: t('lbl.mm'), onChange: (n) => set((x) => { x.x = n; }) }),
        numberField({ value: e.y, step: 0.5, label: 'Y', unit: t('lbl.mm'), onChange: (n) => set((x) => { x.y = n; }) })),
      pair(numberField({ value: e.width, min: 0, step: 0.5, label: t('lbl.w'), unit: t('lbl.mm'), onChange: (n) => set((x) => { x.width = n; }) }),
        numberField({ value: e.height, min: 0, step: 0.5, label: t('lbl.h'), unit: t('lbl.mm'), onChange: (n) => set((x) => { x.height = n; }) })),
      row(t('lbl.rotation'), num({ value: e.rotation ?? 0, min: -360, max: 360, step: 1, unit: '°', label: t('lbl.rotation'),
        onChange: (n) => set((x) => { x.rotation = n || undefined; }) })),
      arrangeActions(false),
    ]));
    return out;
  }

  function shapeRows(e: Element): HTMLElement[] {
    const n = (label: string, value: number, min: number, max: number, step: number, apply: (x: Element, v: number) => void, unit?: string) =>
      row(label, num({ value, min, max, step, unit, label, onChange: (v) => set((x) => apply(x, v)) }));
    switch (e.type) {
      case 'rect': return [n(t('lbl.radius'), e.radius ?? 0, 0, 50, 0.5, (x, v) => { x.radius = v; }, t('lbl.mm'))];
      case 'polygon': return [n(t('lbl.sides'), e.sides ?? 6, 3, 12, 1, (x, v) => { x.sides = v; })];
      case 'star': return [n(t('lbl.points'), e.points ?? 5, 3, 40, 1, (x, v) => { x.points = v; }),
        n(t('lbl.inner'), Math.round((e.inner ?? 0.5) * 100), 10, 95, 5, (x, v) => { x.inner = v / 100; }, '%')];
      case 'scallop': return [n(t('lbl.bumps'), e.bumps ?? 20, 6, 60, 1, (x, v) => { x.bumps = v; }),
        n(t('lbl.depth'), Math.round((e.depth ?? 0.1) * 100), 2, 30, 1, (x, v) => { x.depth = v / 100; }, '%')];
      case 'tag': return [n(t('lbl.notch'), e.notch ?? 4, 0, Math.min(e.width, e.height) / 2, 0.5, (x, v) => { x.notch = v; }, t('lbl.mm')),
        n(t('lbl.hole'), e.hole ?? 0, 0, e.height, 0.5, (x, v) => { x.hole = v; }, t('lbl.mm'))];
      default: return [];
    }
  }

  /** The fill as drawn: the style's brush, or a classic rectangle's or oval's `fill` flag. */
  const fillOf = (e: Element): Brush => e.style?.fill ?? ((e.type === 'rect' || e.type === 'ellipse') && e.fill ? { type: 'solid', color: '#000000' } : { type: 'none' });
  const stopsOf = (b: Brush): Stop[] => (b.type === 'linear' || b.type === 'radial' ? b.stops
    : [{ offset: 0, color: b.type === 'solid' ? b.color : b.type === 'pattern' ? b.color : '#ffc93c' }, { offset: 1, color: '#c8553d' }]);

  function fillSection(e: Element): HTMLElement {
    const brush = fillOf(e);
    const put = (b: Brush) => set((x) => {
      x.style = { ...x.style, fill: b };
      if (x.type === 'rect' || x.type === 'ellipse') x.fill = false;
    }, undefined, true);
    const rows: Child[] = [row(t('lbl.fillKind'), choice(brush.type, t('lbl.fillKind'), (['none', 'solid', 'linear', 'radial', 'pattern'] as const)
      .map((k) => ({ value: k, label: t(`lbl.fill.${k}`) })), (k) => {
      const base = brush.type === 'solid' ? brush.color : brush.type === 'pattern' ? brush.color : stopsOf(brush)[0].color;
      if (k === 'none') put({ type: 'none' });
      else if (k === 'solid') put({ type: 'solid', color: base });
      else if (k === 'linear') put({ type: 'linear', stops: stopsOf(brush), angle: 90 });
      else if (k === 'radial') put({ type: 'radial', stops: stopsOf(brush) });
      else put({ type: 'pattern', pattern: 'dots', color: base, background: '#ffffff', size: 3 });
    }, 'lbl-fill-kind'))];
    if (brush.type === 'solid') rows.push(row(t('lbl.colour'), colorWell({ label: t('lbl.colour'), value: brush.color, onChange: (c) => put({ type: 'solid', color: c ?? '#000000' }) })));
    if (brush.type === 'linear' || brush.type === 'radial') {
      const stops = brush.stops;
      const well = (i: number, label: string) => colorWell({ label, value: stops[i]?.color ?? '#000000',
        onChange: (c) => put({ ...brush, stops: stops.map((s, j) => (j === i ? { ...s, color: c ?? '#000000' } : s)) }) });
      rows.push(row(t('lbl.gradient'), el('span', { className: 'lbl-wells' }, well(0, t('lbl.gradientFrom')), icon('next', 'icon small'), well(stops.length - 1, t('lbl.gradientTo')))));
      if (brush.type === 'linear') rows.push(row(t('lbl.angle'), num({ value: brush.angle ?? 0, min: -360, max: 360, step: 15, unit: '°', label: t('lbl.angle'),
        onChange: (n) => put({ ...brush, angle: n }) })));
    }
    if (brush.type === 'pattern') {
      rows.push(row(t('lbl.pattern'), choice(brush.pattern, t('lbl.pattern'), (['dots', 'stripes', 'grid', 'checks', 'waves'] as const)
        .map((p) => ({ value: p, label: t(`lbl.pattern.${p}`) })), (p) => put({ ...brush, pattern: p as PatternKind }))),
      row(t('lbl.colour'), el('span', { className: 'lbl-wells' },
        colorWell({ label: t('lbl.patternColour'), value: brush.color, onChange: (c) => put({ ...brush, color: c ?? '#000000' }) }),
        colorWell({ label: t('lbl.patternBackground'), value: brush.background ?? null, allowNone: true, onChange: (c) => put({ ...brush, background: c ?? undefined }) }))),
      row(t('lbl.patternSize'), num({ value: brush.size ?? 3, min: 0.8, max: 20, step: 0.5, unit: t('lbl.mm'), label: t('lbl.patternSize'),
        onChange: (n) => put({ ...brush, size: n }) })));
    }
    return section(t('lbl.fillTitleSection'), rows);
  }

  function outlineSection(e: Element): HTMLElement {
    const legacy = e.type === 'line' ? e.stroke ?? 0.3 : (e.type === 'rect' || e.type === 'ellipse') && !e.fill ? e.stroke ?? 0.3
      : !e.style?.fill ? 0.3 : 0;
    const line: Stroke = e.style?.stroke ?? { color: '#000000', width: legacy };
    const put = (patch: Partial<Stroke>) => set((x) => { x.style = { ...x.style, stroke: { color: '#000000', width: legacy, ...x.style?.stroke, ...patch } }; },
      undefined, true);
    const dash = !line.dash?.length ? 'solid' : line.round && line.dash[0] === 0 ? 'dots' : 'dashes';
    return section(t('lbl.outline'), [
      row(t('lbl.colour'), colorWell({ label: t('lbl.outlineColour'), value: (line.width ?? 0) > 0 ? line.color ?? '#000000' : null, allowNone: true,
        onChange: (c) => put(c ? { color: c, width: (line.width ?? 0) > 0 ? line.width : 0.4 } : { width: 0 }) })),
      row(t('lbl.stroke'), num({ value: line.width ?? 0, min: 0, max: 20, step: 0.1, unit: t('lbl.mm'), label: t('lbl.stroke'), onChange: (n) => put({ width: n }) })),
      row(t('lbl.dash'), segmented({ value: dash, label: t('lbl.dash'), items: [
        { value: 'solid', label: t('lbl.dash.solid') }, { value: 'dashes', label: t('lbl.dash.dashes') }, { value: 'dots', label: t('lbl.dash.dots') }],
      onChange: (v) => put(v === 'solid' ? { dash: undefined, round: undefined } : v === 'dashes' ? { dash: [2, 1], round: undefined } : { dash: [0, 1], round: true }) })),
      ...(e.type === 'line' ? [] : [row(t('lbl.double'), num({ value: line.double ?? 0, min: 0, max: 10, step: 0.25, unit: t('lbl.mm'), label: t('lbl.double'),
        onChange: (n) => put({ double: n || undefined }) }))]),
    ]);
  }

  function arrangeActions(multi: boolean): HTMLElement {
    const grouped = selection().some((e) => e.group);
    return el('div', { className: 'lbl-actions' },
      actionButton(t('lbl.forward'), () => arrange('forward'), { icon: 'up' }),
      actionButton(t('lbl.backward'), () => arrange('backward'), { icon: 'down' }),
      actionButton(t('lbl.front'), () => arrange('front')),
      actionButton(t('lbl.back'), () => arrange('back')),
      multi && !grouped ? actionButton(t('lbl.group'), () => groupCommand('group')) : null,
      grouped ? actionButton(t('lbl.ungroup'), () => groupCommand('ungroup')) : null,
      actionButton(t('lbl.duplicate'), duplicate, { icon: 'copy' }),
      actionButton(t('lbl.deleteElement'), () => removeElements(selected), { icon: 'close', className: 'danger lbl-delete' }));
  }

  /** Nothing selected: the template's layouts for this sticker, the palettes and the label itself. */
  function designSections(): HTMLElement[] {
    const out: HTMLElement[] = [];
    if (template) {
      const grid = el('div', { className: 'lbl-variants' });
      const key = `${doc.output.target}:${doc.output.stock}:${doc.label.width}x${doc.label.height}:${doc.output.printer}`;
      const show = (list: Variant[]) => {
        grid.replaceChildren(...list.slice(0, 8).map((v, i) => {
          const b = el('button', { type: 'button', className: 'lbl-variant', title: t('lbl.variantN', { n: i + 1 }), aria: { label: t('lbl.variantN', { n: i + 1 }) },
            dataset: { variant: v.id } });
          b.style.aspectRatio = `${v.document.label.width} / ${v.document.label.height}`;
          api<string>('labelSvg', { document: v.document, index: 0 }).then((svg) => b.append(svgImage(svg, '')), () => b.append(icon('warn')));
          b.addEventListener('click', () => attempt(() => applyVariant(v)));
          return b;
        }));
        if (!list.length) grid.append(el('p', { className: 'lbl-note', textContent: t('lbl.noVariants') }));
      };
      if (variants && variantsFor === key) show(variants);
      else {
        grid.append(el('p', { className: 'lbl-note' }, el('span', { className: 'spinner' })));
        const request = doc.output.target === 'roll'
          ? { id: template, lang: lang(), width: doc.label.width, height: doc.label.height, shape: doc.label.shape, printer: doc.output.printer }
          : { id: template, lang: lang(), stock: doc.output.stock };
        api<{ variants: Variant[] }>('variants', request).then((r) => {
          variants = r.variants;
          variantsFor = key;
          show(r.variants);
        }, (error) => grid.replaceChildren(el('p', { className: 'lbl-note', textContent: message(error) })));
      }
      out.push(section(t('lbl.variants'), [el('p', { className: 'lbl-note', textContent: t('lbl.variantsText') }), grid]));
    }
    const palettes = el('div', { className: 'lbl-palettes' }, ...cat.palettes.map((p) => {
      const b = el('button', { type: 'button', className: 'lbl-palette', title: paletteName(p), dataset: { palette: p.id } },
        el('span', { className: 'lbl-palette-dots' }, ...p.colors.map((c) => { const dot = el('span'); dot.style.background = c; return dot; })),
        el('span', { className: 'lbl-palette-name', textContent: paletteName(p) }));
      b.addEventListener('click', () => busy(b, () => applyPalette(p.id)));
      return b;
    }));
    out.push(section(t('lbl.palettes'), [palettes], { collapsed: !!template }));
    out.push(section(t('lbl.label'), [
      row(t('lbl.labelSizeShort'), el('span', { className: 'lbl-value-text', textContent: size(doc.label.width, doc.label.height) })),
      row(t('lbl.shapeLabel'), el('span', { className: 'lbl-value-text', textContent: t(`lbl.labelShape.${doc.label.shape}`) })),
      el('div', { className: 'lbl-actions' },
        actionButton('PNG', () => exportLabel('png'), { icon: 'download' }),
        actionButton('PDF', () => exportLabel('pdf'), { icon: 'download' })),
    ]));
    return out;
  }

  function layersSection(): HTMLElement {
    const list = el('div', { className: 'lbl-layers', role: 'listbox', aria: { label: t('lbl.elements'), multiselectable: 'true' } });
    for (const e of [...doc.elements].reverse()) {
      const on = selected.includes(e.id);
      const b = el('button', { type: 'button', role: 'option', className: `lbl-layer${e.hidden ? ' hidden-element' : ''}`, dataset: { element: e.id },
        aria: { selected: String(on) } }, icon(ICON_OF[e.type], 'icon small'), el('span', { className: 'lbl-layer-name', textContent: elementTitle(e), dir: 'auto' }),
        e.group ? el('span', { className: 'lbl-layer-group', textContent: '⧉' }) : null);
      b.addEventListener('click', (ev) => {
        if (ev.shiftKey || ev.metaKey || ev.ctrlKey) select(on ? selected.filter((id) => id !== e.id) : [...selected, e.id]);
        else select(groupOf([e.id]));
      });
      const hide = el('button', { type: 'button', className: 'tool lbl-layer-eye', title: e.hidden ? t('lbl.show') : t('lbl.hide'),
        aria: { label: e.hidden ? t('lbl.show') : t('lbl.hide'), pressed: String(!!e.hidden) } }, icon(e.hidden ? 'close' : 'check', 'icon small'));
      hide.addEventListener('click', () => edit((d) => { const x = d.elements.find((y) => y.id === e.id); if (x) x.hidden = !x.hidden || undefined; }));
      list.append(el('div', { className: 'lbl-layer-row' }, b, hide));
    }
    if (!doc.elements.length) list.append(el('p', { className: 'lbl-note', textContent: t('lbl.noElements') }));
    return section(t('lbl.elements'), [list]);
  }

  // MARK: Toolbar and menus

  const undoButton = tool('undo', `${t('edit.undo')} (${shortcut('Z')})`, undo);
  const redoButton = tool('redo', `${t('edit.redo')} (${MAC ? '⇧⌘Z' : 'Ctrl+Y'})`, redo);
  const targetControl = segmented<'sheet' | 'roll'>({ value: doc.output.target, label: t('lbl.printOn'), items: [
    { value: 'sheet', label: t('lbl.targetSheet') }, { value: 'roll', label: t('lbl.targetRoll') }],
  onChange: (value) => edit((d) => {
    d.output.target = value;
    if (value === 'roll') d.output.printer = (cat.printers.find((p) => p.id === d.output.printer) ?? cat.printers[0]).id;
    page = 0;
  }, { rebuild: false }).then(() => rebuildPanels(true)) });
  targetControl.classList.add('lbl-switch');
  /** The roll printer: one select kept across inspector rebuilds (the assistant sets it even while the label is shown). */
  const printerSelect = choice(doc.output.printer, t('lbl.printer'), cat.printers.map((p) => ({ value: p.id, label: p.name })),
    (value) => edit((d) => {
      d.output.printer = value;
      if (cat.printers.find((p) => p.id === value)?.language === 'brother-raster') d.output.media ??= BROTHER_MEDIA[0];
      else delete d.output.media;
    }, { rebuild: false }).then(() => rebuildPanels(true)), 'lbl-printer');
  const shapeButton = tool('frame', t('lbl.addShape'), () => {});
  shapeButton.append(icon('down', 'icon small'));
  dropdown(shapeButton, shapeItems, { label: t('lbl.addShape') });
  const insertTools = [
    tool('text', t('lbl.addText'), () => addElement('text')),
    tool('qr', t('lbl.addCode'), () => addElement('code')),
    shapeButton,
    tool('labels', t('lbl.addIcon'), () => chooseIcon()),
    tool('picture', t('lbl.addPicture'), () => pictureInput.click()),
    tool('mark', t('lbl.addMark'), () => addElement('mark')),
  ];
  insertTools.forEach((b, i) => { b.dataset.add = ['text', 'code', 'shape', 'icon', 'picture', 'mark'][i]; });
  // Label | Sheet (or Roll): the label to design, or the whole print with its sheet or printer settings in the inspector.
  const viewControl = segmented<'sheet' | 'label'>({ value: view, label: t('lbl.view'), items: [
    { value: 'label', label: t('lbl.label') }, { value: 'sheet', label: t('lbl.sheet') }], onChange: setView });
  viewControl.classList.add('lbl-view');
  const dataToggle = tool('borderAll', t('lbl.data'), () => showData(dataPanel.hidden));
  dataToggle.classList.add('lbl-data-toggle');
  const printButton = el('button', { type: 'button', className: 'outline-button lbl-print-button' }, icon('print'), el('span', { textContent: t('lbl.print') }));
  printButton.addEventListener('click', printDialog);

  function updateTools() {
    undoButton.disabled = !undoStack.length;
    redoButton.disabled = !redoStack.length;
    targetControl.set(doc.output.target);
    const printView = viewControl.querySelectorAll<HTMLButtonElement>('[role="radio"]')[1];
    const name = doc.output.target === 'roll' ? t('lbl.roll') : t('lbl.sheet');
    if (printView.textContent !== name) Object.assign(printView, { textContent: name, title: name }).setAttribute('aria-label', name);
  }

  /** View Sheet (or Roll): where the labels go, used stickers, the check and how to print. */
  function printSections(): HTMLElement[] {
    const out = [section(t('lbl.printOn'), [targetControl]), outputSection()];
    out.push(section(t('lbl.check'), [checkBox]));
    out.push(doc.output.target === 'sheet'
      ? section(t('lbl.printTitle'), [el('div', { className: 'lbl-actions' },
        actionButton(t('lbl.calibrate'), printDialog, { icon: 'print', className: 'lbl-calibrate' }),
        actionButton(t('lbl.savePdf'), () => sheetPdf(false), { icon: 'download' }))])
      : section(t('lbl.howToPrint'), [el('p', { className: 'lbl-note', textContent: t('lbl.rollHow') }), el('div', { className: 'lbl-actions' },
        actionButton(t('lbl.rollPdf'), rollPdf, { icon: 'download' }),
        actionButton(t('lbl.printerFile'), printerFile, { icon: 'download' }))]));
    return out;
  }

  const editItems = (): MenuItem[] => [
    { label: t('edit.undo'), icon: 'undo', shortcut: shortcut('Z'), run: undo, disabled: !undoStack.length },
    { label: t('edit.redo'), icon: 'redo', shortcut: MAC ? '⇧⌘Z' : 'Ctrl+Y', run: redo, disabled: !redoStack.length },
    SEP,
    { label: t('lbl.duplicate'), icon: 'copy', run: duplicate, disabled: !selected.length },
    { label: t('lbl.deleteElement'), icon: 'close', run: () => removeElements(selected), disabled: !selected.length },
    { label: t('lbl.selectAll'), run: () => select(doc.elements.filter((e) => !e.hidden && !e.locked).map((e) => e.id)), disabled: !doc.elements.length },
  ];
  const arrangeItems = (): MenuItem[] => [
    { label: t('lbl.front'), run: () => arrange('front'), disabled: !selected.length },
    { label: t('lbl.forward'), run: () => arrange('forward'), disabled: !selected.length },
    { label: t('lbl.backward'), run: () => arrange('backward'), disabled: !selected.length },
    { label: t('lbl.back'), run: () => arrange('back'), disabled: !selected.length },
    SEP,
    { label: t('lbl.group'), run: () => groupCommand('group'), disabled: selected.length < 2 },
    { label: t('lbl.ungroup'), run: () => groupCommand('ungroup'), disabled: !selection().some((e) => e.group) },
  ];
  const labelItems = (): MenuItem[] => [
    { label: t('lbl.targetSheet'), radio: true, checked: doc.output.target === 'sheet', run: () => targetControl.querySelector<HTMLButtonElement>('button')?.click() },
    { label: t('lbl.targetRoll'), radio: true, checked: doc.output.target === 'roll', run: () => targetControl.querySelectorAll<HTMLButtonElement>('button')[1]?.click() },
    SEP,
    { label: t('lbl.changeSheet'), icon: 'sheet', run: chooseSheet, disabled: doc.output.target === 'roll' },
    { label: t('lbl.data'), checked: !dataPanel.hidden, run: () => showData(dataPanel.hidden) },
    { label: t('lbl.palettes'), submenu: () => cat.palettes.map((p) => ({ label: paletteName(p), run: () => applyPalette(p.id) })) },
    SEP,
    { label: t('lbl.label'), radio: true, checked: view === 'label', run: () => setView('label') },
    { label: doc.output.target === 'roll' ? t('lbl.roll') : t('lbl.sheet'), radio: true, checked: view === 'sheet', run: () => setView('sheet') },
  ];
  const printItems = (): MenuItem[] => doc.output.target === 'sheet' ? [
    { label: t('lbl.testSheet'), icon: 'print', actionId: 'test_sheet', run: () => sheetPdf(true) },
    { label: t('lbl.savePdf'), icon: 'download', actionId: 'sheet_pdf', run: () => sheetPdf(false) },
    { label: t('lbl.calibrate'), run: printDialog },
  ] : [
    { label: t('lbl.printerFile'), icon: 'download', actionId: 'printer_file', run: printerFile },
    { label: t('lbl.rollPdf'), icon: 'download', run: rollPdf },
  ];

  inspector.append(el('div', { className: 'lbl-inspector-host' }, editPanels));
  let dataShown = true;
  try { dataShown = localStorage.getItem(DATA_KEY) !== '0'; } catch { /* shown by default */ }
  dataPanel.hidden = !dataShown;
  dataToggle.setAttribute('aria-pressed', String(dataShown));
  viewControl.set(view);
  rebuildPanels(true);
  void changed(0);

  const api_: EditorApi = {
    doc: () => doc, report: () => report, summary: () => statusText.textContent ?? '', selected: () => selected,
    edit: async (mutate) => { await edit(mutate); rebuildPanels(true); },
    setTable, selectElement: (id) => select(groupOf([id])), sheetPdf, printerFile,
    save: async () => {
      const text = JSON.stringify(doc, null, 2) + '\n';
      if (!(await ctx.save(text, 'lbl42'))) return;
      saved = JSON.stringify(JSON.parse(text));
      ctx.changed();
    },
    fitStock,
    fields: () => [
      ...field('target', t('lbl.printOn'), targetControl),
      ...field('copies', t('lbl.copies'), dataPanel.querySelector('.lbl-copies')),
      ...field('fill_sheet', t('lbl.fillSheet'), dataPanel.querySelector('.lbl-fill-sheet'), { event: 'change' }),
      ...field('label_count', t('lbl.count'), dataPanel.querySelector('.lbl-count'), { event: 'change' }),
      ...field('serial_prefix', t('lbl.prefix'), dataPanel.querySelector('.lbl-prefix')),
      ...field('printer', t('lbl.printer'), printerSelect, { event: 'change' }),
      ...field('element_content', t('lbl.text'), inspector.querySelector('.lbl-content')),
    ],
  };
  active = { api: api_ };

  return {
    body, inspector,
    toolbar: [undoButton, redoButton, 'sep', viewControl, 'sep', ...insertTools, 'sep', dataToggle],
    actions: [printButton],
    exports: [{ label: t('lbl.sheetPdfExport'), ext: 'pdf', run: () => (doc.output.target === 'roll' ? rollPdf() : sheetPdf(false)) }],
    extraExports: [
      { label: t('lbl.testSheet'), run: () => sheetPdf(true) },
      { label: t('lbl.printerFile'), run: printerFile },
      { label: t('lbl.labelPng'), run: () => exportLabel('png') },
      { label: t('lbl.labelPdf'), run: () => exportLabel('pdf') },
    ],
    menus: [
      { label: t('menu.edit'), items: editItems },
      { label: t('lbl.insert'), items: insertItems },
      { label: t('lbl.arrange'), items: arrangeItems },
      { label: t('lbl.label'), items: labelItems },
      { label: t('lbl.print'), items: printItems },
    ],
    download: async () => api_.save(),
    dirty: () => JSON.stringify(doc) !== saved,
    edited: () => undoStack.length > 0 || JSON.stringify(doc) !== initial,
    undo, redo,
    keydown: (e) => {
      if ((e.key === 'Delete' || e.key === 'Backspace') && selected.length) { e.preventDefault(); removeElements(selected); }
      else if (e.key === 'Escape' && selected.length) select([]);
    },
    dispose: () => {
      disposed = true;
      for (const c of canvases) c.dispose();
      if (active?.api === api_) active = null;
    },
  };
}

const field = (id: string, label: string, node: HTMLElement | null, options: Partial<UtilityField> = {}): UtilityField[] =>
  node ? [{ id, label, node, ...options }] : [];

// MARK: - Assistant: the same commands for the file assistant on the LBL42 screen

function mountAssistant(app: FileApp) {
  mountUtilityAssistant('labels', () => active?.api.fields() ?? [], () => {
    const ed = active?.api;
    const cmds: UtilityAction[] = [
      { id: 'open_template', pane: '', label: t('lbl.shelfHome'), value: 'jars | moving | addresses | names | wifi | prices | blank | stock-items | location | component | reel | asset | cable-flag | serials | gs1',
        run: async (value?: string) => {
          const cat = await catalogue();
          const info = cat.templates.find((x) => x.id === value);
          if (!info) throw new Error('Choose one of the listed templates.');
          await openLabel(app, await api<Doc>('template', { id: info.id, lang: lang() }), info.title, info.id);
          await waitForEditor();
        } },
      { id: 'find_sheet', pane: '', label: t('lbl.searchPlaceholder'), value: 'Pack number, size like 70x37 or labels per sheet', run: async (value?: string) => {
        const found = await api<StockRow[]>('stocks', { query: value ?? '' });
        if (!found.length) throw new Error('No sheet in the catalogue matches.');
        if (active) await active.api.fitStock(found[0]);
        else {
          const blank = await api<Doc>('template', { id: 'blank', lang: lang() });
          fitToStock(blank, found[0]);
          await openLabel(app, blank, packName(found[0].name));
          await waitForEditor();
        }
      } },
    ];
    if (ed) {
      const d = ed.doc();
      cmds.push(
        { id: 'set_list', pane: '', label: t('lbl.paste'), value: 'Rows as CSV or tab-separated text, first line headers', run: async (value?: string) => {
          await ed.setTable(await api<Table>('import', { text: value ?? '', header: true }));
        } },
        { id: 'select_element', pane: '', label: t('lbl.elements'), value: d.elements.map((e) => e.id).join(' | '), run: (value?: string) => {
          if (!d.elements.some((e) => e.id === value)) throw new Error('Choose one of the listed elements.');
          ed.selectElement(value!);
        } },
        { id: 'toggle_used_place', pane: '', label: t('lbl.markUsed'), value: `Place number on the first sheet, 1 to ${ed.report()?.perPage ?? 1}`, run: async (value?: string) => {
          const n = Number(value) - 1;
          if (!Number.isInteger(n) || n < 0 || n >= (ed.report()?.perPage ?? 0)) throw new Error('Choose a place on the sheet.');
          await ed.edit((doc) => {
            const used = new Set(doc.output.used ?? []);
            if (used.has(n)) used.delete(n); else used.add(n);
            doc.output.used = [...used].sort((a, b) => a - b);
          });
        } },
        { id: 'download_test_sheet', pane: '', label: t('lbl.testSheet'), disabled: d.output.target !== 'sheet', run: () => ed.sheetPdf(true) },
        { id: 'download_sheet_pdf', pane: '', label: t('lbl.savePdf'), disabled: d.output.target !== 'sheet', run: () => ed.sheetPdf(false) },
        { id: 'download_printer_file', pane: '', label: t('lbl.printerFile'), disabled: d.output.target !== 'roll', run: ed.printerFile },
        { id: 'save_lbl42', pane: '', label: t('lbl.saveFile'), run: ed.save },
      );
    }
    return cmds;
  }, () => {
    const ed = active?.api;
    if (!ed) return { screen: 'gallery' };
    const d = ed.doc();
    const report = ed.report();
    return {
      mode: d.batch.mode, target: d.output.target, stock: report?.stock.name, labelSize: size(d.label.width, d.label.height),
      summary: ed.summary(), columns: d.data?.headers ?? [], rows: d.data?.rows.length ?? 0, usedPlaces: d.output.used?.map((u) => u + 1),
      elements: d.elements.map((e) => ({ id: e.id, type: e.type, content: e.content, symbol: e.symbol, icon: e.icon })), selectedElements: ed.selected(),
      problems: report?.problems.slice(0, 10).map((p) => ({ label: p.label + 1, row: p.sourceRow, message: p.message })),
    };
  }, app.section);
}

/** Waits until a newly opened editor has drawn its first state. */
async function waitForEditor() {
  for (let i = 0; i < 200 && !document.querySelector('#lbl42 .lbl-center[data-ready]'); i++) await new Promise((r) => setTimeout(r, 25));
}
