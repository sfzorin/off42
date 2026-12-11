// Images: the web counterpart of IMG42 (docs/macos.md "IMG42"). Each open picture is an engine handle over
// img42-core (crates/off42-wasm/src/image.rs) with its own Undo history; every committed operation is one step.
// The page shows the engine's pixels on a canvas, draws unfinished markup on an overlay canvas at image resolution
// and sends the finished artwork to the engine to composite, so what is shown is what gets saved.
import { el } from '../dom';
import { call, json } from '../engine';
import { t } from '../i18n';
import { icon } from '../icons';
import { type Context, type Editor, statusZoom } from '../shell/app';
import { colorButton, numberField, ObjectLayer, pair, reveal, row, section, segmented, slider, stepper, thumbRail, type Box } from '../shell/kit';
import { ask, busy, notify, tool, type MenuItem, SEP, showAttached } from '../shell/ui';
import { download, extension, MAC, message, MIME, percent, shortcut, stem } from '../shell/util';
import { chooseMark } from '../shared/marks';
import { type Provenance, provenanceView, type SaveLoss, saveLoss } from './image-provenance';

type Info = { width: number; height: number; dirty: boolean; canUndo: boolean; canRedo: boolean; deep: boolean; dpi: [number, number] | null };
/** `prov` describes the file's bytes `provOf` (as opened, then as last saved); `provSaved` what saving did to it. */
type Pic = { id: number; name: string; ext: string; bytes: Uint8Array; info: Info; edited: boolean;
  prov?: Provenance; provOf?: Uint8Array; provOpened?: Provenance; provSaved?: SaveLoss };
type ToolId = 'select' | 'crop' | 'pen' | 'highlighter' | 'line' | 'arrow' | 'rect' | 'ellipse' | 'text' | 'eraser';
type Adjust = Record<(typeof ADJUSTMENTS)[number]['key'], number>;

const ZOOMS = [10, 25, 33, 50, 67, 100, 150, 200, 300, 400, 800];
const ADJUSTMENTS = [
  { key: 'brightness', min: -255, max: 255, neutral: 0, label: 'images.brightness' },
  { key: 'contrast', min: -100, max: 100, neutral: 0, label: 'images.contrast' },
  { key: 'saturation', min: -100, max: 100, neutral: 0, label: 'images.saturation' },
  { key: 'exposure', min: -400, max: 400, neutral: 0, label: 'images.exposure', format: (v: number) => (v / 100).toFixed(2) },
  { key: 'gamma', min: 10, max: 400, neutral: 100, label: 'images.gamma', format: (v: number) => (v / 100).toFixed(2) },
  { key: 'temperature', min: -100, max: 100, neutral: 0, label: 'images.temperature' },
  { key: 'shadows', min: -100, max: 100, neutral: 0, label: 'images.shadows' },
  { key: 'highlights', min: -100, max: 100, neutral: 0, label: 'images.highlights' },
  { key: 'sharpness', min: 0, max: 100, neutral: 0, label: 'images.sharpness' },
] as const;
const ASPECTS: { value: string; ratio: number | 'original' | null }[] = [
  { value: 'free', ratio: null }, { value: 'original', ratio: 'original' }, { value: '1:1', ratio: 1 },
  { value: '4:3', ratio: 4 / 3 }, { value: '3:2', ratio: 3 / 2 }, { value: '16:9', ratio: 16 / 9 },
];
const neutral = (): Adjust => Object.fromEntries(ADJUSTMENTS.map((a) => [a.key, a.neutral])) as Adjust;
const rgb = (hex: string) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));

/** Decodes the engine's framed RGBA (width, height as LE u32, then pixels). */
function unframe(data: Uint8Array): ImageData {
  const view = new DataView(data.buffer, data.byteOffset, 8);
  const w = view.getUint32(0, true), h = view.getUint32(4, true);
  return new ImageData(new Uint8ClampedArray(data.buffer as ArrayBuffer, data.byteOffset + 8, w * h * 4), w, h);
}

export async function viewImage(ctx: Context): Promise<Editor> {
  const formats = await call<string[]>('imageSaveFormats');
  const pics: Pic[] = [];
  let index = 0;
  let closed = false;
  const pic = () => pics[index];
  const changed = ctx.changed;

  // MARK: Canvas, overlay and layout
  const canvas = el('canvas', { className: 'image-canvas', aria: { label: ctx.file.name }, role: 'img' });
  const overlay = el('canvas', { className: 'image-overlay' });
  const wrap = el('div', { className: 'image-wrap' }, canvas, overlay);
  const stage = el('div', { className: 'image-stage', tabIndex: 0, aria: { label: t('nav.images') } }, wrap);
  const pending = el('div', { className: 'image-pending', hidden: true });
  const body = el('div', { className: 'image-editor' }, stage, pending);
  const g = canvas.getContext('2d')!;
  const og = overlay.getContext('2d', { willReadFrequently: true })!;
  const dimensions = el('span', { className: 'slide-position image-dimensions', dir: 'ltr' });
  const position = el('span', { className: 'slide-position image-position', dir: 'ltr', hidden: true });

  let zoom = 0; // 0 = fit
  let zoomStatus: { sync: () => void } | undefined;
  let scale = 1;
  const width = () => pic()?.info.width ?? 1;
  const height = () => pic()?.info.height ?? 1;
  const fitScale = () => {
    const r = stage.getBoundingClientRect();
    return Math.max(0.01, Math.min((r.width - 32) / width(), (r.height - 32) / height()));
  };
  const layout = () => {
    scale = zoom === 0 ? fitScale() : zoom / 100;
    const w = width() * scale, h = height() * scale;
    for (const c of [canvas, overlay]) { c.style.width = `${w}px`; c.style.height = `${h}px`; }
    wrap.style.width = `${w}px`;
    wrap.style.height = `${h}px`;
    canvas.classList.toggle('pixelated', scale > 2);
    layer.layout();
    zoomLabel.textContent = zoom === 0 ? `${t('menu.fit')} · ${percent(Math.round(scale * 100))}` : percent(zoom);
    zoomStatus?.sync();
    if (textBox.parentNode) placeTextBox();
  };
  new ResizeObserver(() => { if (zoom === 0) layout(); }).observe(stage);
  /** Sets the zoom; `at` keeps that client point over the same image pixel. */
  const setZoom = (next: number, at?: { x: number; y: number }) => {
    const r = stage.getBoundingClientRect();
    const anchor = at ?? { x: r.left + r.width / 2, y: r.top + r.height / 2 };
    const before = imagePoint(anchor);
    zoom = next === 0 ? 0 : Math.max(5, Math.min(1600, next));
    layout();
    const wr = wrap.getBoundingClientRect();
    stage.scrollLeft += wr.left + before.x * scale - anchor.x;
    stage.scrollTop += wr.top + before.y * scale - anchor.y;
  };
  const stepZoom = (direction: number) => {
    const now = Math.round(scale * 100);
    const next = direction > 0 ? ZOOMS.find((z) => z > now) : [...ZOOMS].reverse().find((z) => z < now);
    setZoom(next ?? (direction > 0 ? 1600 : 5));
  };
  const imagePoint = (e: { clientX?: number; clientY?: number; x?: number; y?: number }) => {
    const r = canvas.getBoundingClientRect();
    return { x: ((e.clientX ?? e.x ?? 0) - r.left) / scale, y: ((e.clientY ?? e.y ?? 0) - r.top) / scale };
  };

  // MARK: Engine round trips (one at a time, so quick clicks cannot overtake each other)
  let chain: Promise<unknown> = Promise.resolve();
  const run = <T>(job: () => Promise<T>): Promise<T | undefined> => {
    const next = chain.then(() => (closed ? undefined : job()));
    chain = next.catch(() => {});
    return next;
  };
  const paint = async () => {
    const p = pic();
    const pixels = unframe(await call<Uint8Array>('imgPixels', p.id));
    if (closed || p !== pic()) return;
    canvas.width = overlay.width = pixels.width;
    canvas.height = overlay.height = pixels.height;
    g.putImageData(pixels, 0, 0);
    showing = 'image';
  };
  let showing: 'image' | 'preview' = 'image';
  const accept = async (state: string) => {
    const p = pic();
    p.info = JSON.parse(state) as Info;
    p.edited ||= p.info.dirty || p.info.canUndo;
    await paint();
    update();
    rail.redraw(index);
    changed();
  };
  /** Runs one engine request on the current picture (a JSON op, or a call that returns the state). */
  const edit = (op: Record<string, unknown> | (() => Promise<string>)) => run(async () => {
    cancelGesture();
    await accept(typeof op === 'function' ? await op() : await call<string>('imgApply', pic().id, JSON.stringify(op)));
  }).catch((error) => { notify(message(error), 'warn'); });
  const undo = () => edit({ op: 'undo' });
  const redo = () => edit({ op: 'redo' });

  // MARK: Tools and styles
  let current: ToolId = 'select';
  let colour = '#d81e35';
  let lineWidth = 6;
  let fontSize = 48;
  const toolButtons = new Map<ToolId, HTMLButtonElement>();
  const toolDefs: { id: ToolId; icon: string; label: string }[] = [
    { id: 'select', icon: 'hand', label: t('images.hand') },
    { id: 'crop', icon: 'crop', label: t('images.crop') },
    { id: 'pen', icon: 'pen', label: t('images.pen') },
    { id: 'highlighter', icon: 'highlighter', label: t('images.highlighter') },
    { id: 'line', icon: 'line', label: t('images.line') },
    { id: 'arrow', icon: 'arrow', label: t('images.arrow') },
    { id: 'rect', icon: 'frame', label: t('images.rectangle') },
    { id: 'ellipse', icon: 'ellipse', label: t('images.ellipse') },
    { id: 'text', icon: 'text', label: t('images.text') },
    { id: 'eraser', icon: 'eraser', label: t('images.eraser') },
  ];
  for (const d of toolDefs) {
    const b = tool(d.icon, d.label, () => setTool(current === d.id && d.id !== 'select' ? 'select' : d.id));
    b.setAttribute('aria-pressed', 'false');
    b.dataset.tool = d.id;
    toolButtons.set(d.id, b);
  }
  const colourButton = colorButton({ icon: 'pen', label: t('kit.colour'), value: colour, onChange: (v) => {
    colour = v ?? colour;
    if (textBox.parentNode) textBox.style.color = colour;
  } });
  const sizeStepper = stepper({ value: lineWidth, min: 1, max: 100, label: t('images.width'), onChange: (v) => {
    if (current === 'text') { fontSize = v; if (textBox.parentNode) placeTextBox(); } else lineWidth = v;
  } });
  sizeStepper.classList.add('image-size');
  const setTool = (id: ToolId) => {
    commitText();
    cancelCrop();
    current = id;
    for (const [k, b] of toolButtons) b.setAttribute('aria-pressed', String(k === id));
    stage.dataset.tool = id;
    const sized = id === 'text' ? fontSize : lineWidth;
    sizeStepper.set(sized);
    sizeStepper.title = id === 'text' ? t('images.fontSize') : t('images.width');
    if (id === 'crop') startCrop();
    showInspector();
  };

  // MARK: Drawing gestures on the overlay
  type Gesture = { points: { x: number; y: number }[]; shift: boolean; pointer: number };
  let gesture: Gesture | null = null;
  let panning: { x: number; y: number; left: number; top: number; pointer: number } | null = null;
  let spaceDown = false;
  const touches = new Map<number, { x: number; y: number }>();
  let pinch: { distance: number; zoom: number } | null = null;
  const cancelGesture = () => { gesture = null; og.clearRect(0, 0, overlay.width, overlay.height); };
  const clampPoint = (p: { x: number; y: number }) => ({ x: Math.max(0, Math.min(width() - 1, p.x)), y: Math.max(0, Math.min(height() - 1, p.y)) });
  const drawShape = (c: CanvasRenderingContext2D, kind: ToolId, pts: { x: number; y: number }[], shift: boolean) => {
    const a = pts[0], last = pts[pts.length - 1];
    let b = last;
    if (shift && (kind === 'line' || kind === 'arrow')) {
      const angle = Math.round(Math.atan2(b.y - a.y, b.x - a.x) / (Math.PI / 4)) * (Math.PI / 4);
      const len = Math.hypot(b.x - a.x, b.y - a.y);
      b = { x: a.x + Math.cos(angle) * len, y: a.y + Math.sin(angle) * len };
    } else if (shift && (kind === 'rect' || kind === 'ellipse')) {
      const s = Math.max(Math.abs(b.x - a.x), Math.abs(b.y - a.y));
      b = { x: a.x + Math.sign(b.x - a.x || 1) * s, y: a.y + Math.sign(b.y - a.y || 1) * s };
    }
    c.save();
    c.lineCap = 'round';
    c.lineJoin = 'round';
    c.strokeStyle = c.fillStyle = kind === 'eraser' ? 'rgba(128,128,128,0.55)' : colour;
    c.lineWidth = kind === 'highlighter' ? lineWidth * 3 : lineWidth;
    if (kind === 'highlighter') c.globalAlpha = 0.4;
    c.beginPath();
    if (kind === 'pen' || kind === 'highlighter' || kind === 'eraser') {
      c.moveTo(a.x, a.y);
      if (pts.length === 1) c.lineTo(a.x + 0.01, a.y);
      for (const p of pts.slice(1)) c.lineTo(p.x, p.y);
      c.stroke();
    } else if (kind === 'line' || kind === 'arrow') {
      c.moveTo(a.x, a.y);
      c.lineTo(b.x, b.y);
      c.stroke();
      if (kind === 'arrow' && Math.hypot(b.x - a.x, b.y - a.y) > 1) {
        const angle = Math.atan2(b.y - a.y, b.x - a.x);
        const head = Math.max(10, lineWidth * 3.5);
        c.beginPath();
        c.moveTo(b.x, b.y);
        c.lineTo(b.x - head * Math.cos(angle - Math.PI / 7), b.y - head * Math.sin(angle - Math.PI / 7));
        c.lineTo(b.x - head * Math.cos(angle + Math.PI / 7), b.y - head * Math.sin(angle + Math.PI / 7));
        c.closePath();
        c.fill();
        c.stroke();
      }
    } else if (kind === 'rect') {
      c.strokeRect(Math.min(a.x, b.x), Math.min(a.y, b.y), Math.abs(b.x - a.x), Math.abs(b.y - a.y));
    } else if (kind === 'ellipse') {
      c.ellipse((a.x + b.x) / 2, (a.y + b.y) / 2, Math.abs(b.x - a.x) / 2, Math.abs(b.y - a.y) / 2, 0, 0, Math.PI * 2);
      c.stroke();
    }
    c.restore();
  };
  const redrawGesture = () => {
    og.clearRect(0, 0, overlay.width, overlay.height);
    if (gesture) drawShape(og, current, gesture.points, gesture.shift);
  };
  /** The drawn overlay's opaque bounding box, clamped to the image (null when nothing was drawn). */
  const overlayBounds = (pts: { x: number; y: number }[]) => {
    const pad = (current === 'highlighter' ? lineWidth * 3 : current === 'arrow' ? Math.max(10, lineWidth * 3.5) : lineWidth) + 2;
    const xs = pts.map((p) => p.x), ys = pts.map((p) => p.y);
    // Shift-constrained shapes may extend past the last point; include the square/45° end too.
    const extent = Math.max(...xs) - Math.min(...xs) + Math.max(...ys) - Math.min(...ys);
    const x0 = Math.max(0, Math.floor(Math.min(...xs) - pad - (gesture?.shift ? extent : 0)));
    const y0 = Math.max(0, Math.floor(Math.min(...ys) - pad - (gesture?.shift ? extent : 0)));
    const x1 = Math.min(width(), Math.ceil(Math.max(...xs) + pad + (gesture?.shift ? extent : 0)));
    const y1 = Math.min(height(), Math.ceil(Math.max(...ys) + pad + (gesture?.shift ? extent : 0)));
    return x1 > x0 && y1 > y0 ? { x: x0, y: y0, w: x1 - x0, h: y1 - y0 } : null;
  };
  const commitGesture = () => {
    const done = gesture;
    if (!done) return;
    const box = overlayBounds(done.points);
    if (!box) return cancelGesture();
    const data = og.getImageData(box.x, box.y, box.w, box.h).data;
    if (current === 'eraser') {
      const mask = new Uint8Array(box.w * box.h);
      for (let i = 0; i < mask.length; i++) mask[i] = data[i * 4 + 3] > 0 ? 1 : 0;
      void edit(() => call<string>('imgErase', pic().id, mask, box.x, box.y, box.w, box.h));
    } else {
      void edit(() => call<string>('imgPlace', pic().id, new Uint8Array(data.buffer), box.w, box.h, box.x, box.y, box.w, box.h));
    }
  };
  const drawing = () => ['pen', 'highlighter', 'line', 'arrow', 'rect', 'ellipse', 'eraser'].includes(current);

  stage.addEventListener('pointerdown', (e) => {
    if (e.pointerType === 'touch') {
      touches.set(e.pointerId, { x: e.clientX, y: e.clientY });
      if (touches.size === 2) {
        cancelGesture();
        panning = null;
        const [p, q] = [...touches.values()];
        pinch = { distance: Math.hypot(p.x - q.x, p.y - q.y), zoom: scale * 100 };
        return;
      }
    }
    if (e.button !== 0 && e.pointerType === 'mouse' && e.button !== 1) return;
    if ((e.target as HTMLElement).closest('.kit-layer, .image-text-box')) return;
    const pan = current === 'select' || spaceDown || e.button === 1 || current === 'crop';
    if (pan) {
      if (current === 'crop' && !spaceDown && e.button !== 1) return;
      panning = { x: e.clientX, y: e.clientY, left: stage.scrollLeft, top: stage.scrollTop, pointer: e.pointerId };
      stage.setPointerCapture(e.pointerId);
      stage.classList.add('panning');
      e.preventDefault();
      return;
    }
    if (current === 'text') {
      e.preventDefault();
      if (textBox.parentNode) { commitText(); return; }
      const p = clampPoint(imagePoint(e));
      openTextBox(p.x, p.y);
      return;
    }
    if (!drawing()) return;
    e.preventDefault();
    stage.setPointerCapture(e.pointerId);
    gesture = { points: [clampPoint(imagePoint(e))], shift: e.shiftKey, pointer: e.pointerId };
    redrawGesture();
  });
  stage.addEventListener('pointermove', (e) => {
    if (touches.has(e.pointerId)) touches.set(e.pointerId, { x: e.clientX, y: e.clientY });
    if (pinch && touches.size === 2) {
      const [p, q] = [...touches.values()];
      setZoom(pinch.zoom * Math.hypot(p.x - q.x, p.y - q.y) / Math.max(1, pinch.distance), { x: (p.x + q.x) / 2, y: (p.y + q.y) / 2 });
      return;
    }
    if (panning && e.pointerId === panning.pointer) {
      stage.scrollLeft = panning.left - (e.clientX - panning.x);
      stage.scrollTop = panning.top - (e.clientY - panning.y);
      return;
    }
    if (!gesture || e.pointerId !== gesture.pointer) return;
    const p = clampPoint(imagePoint(e));
    if (['pen', 'highlighter', 'eraser'].includes(current)) gesture.points.push(p);
    else gesture.points[1] = p;
    gesture.shift = e.shiftKey;
    redrawGesture();
  });
  const release = (e: PointerEvent) => {
    touches.delete(e.pointerId);
    if (touches.size < 2) pinch = null;
    if (panning && e.pointerId === panning.pointer) { panning = null; stage.classList.remove('panning'); return; }
    if (gesture && e.pointerId === gesture.pointer) {
      if (e.type === 'pointercancel') cancelGesture(); else commitGesture();
    }
  };
  stage.addEventListener('pointerup', release);
  stage.addEventListener('pointercancel', release);
  stage.addEventListener('wheel', (e) => {
    if (!e.ctrlKey && !e.metaKey) return;
    e.preventDefault();
    setZoom(scale * 100 * Math.exp(-e.deltaY / 300), { x: e.clientX, y: e.clientY });
  }, { passive: false });
  stage.addEventListener('dblclick', (e) => {
    if (current !== 'select') return;
    setZoom(zoom === 0 ? 100 : 0, { x: e.clientX, y: e.clientY });
  });

  // MARK: Text tool: a text box over the image, drawn into the image on Enter or when it loses focus
  const textBox = el('textarea', { className: 'image-text-box', spellcheck: false, rows: 1, aria: { label: t('images.text') } });
  let textAt = { x: 0, y: 0 };
  const placeTextBox = () => {
    textBox.style.left = `${textAt.x * scale}px`;
    textBox.style.top = `${textAt.y * scale}px`;
    textBox.style.fontSize = `${fontSize * scale}px`;
    textBox.style.color = colour;
    textBox.style.height = 'auto';
    textBox.style.height = `${textBox.scrollHeight}px`;
  };
  const openTextBox = (x: number, y: number) => {
    textAt = { x, y };
    textBox.value = '';
    wrap.append(textBox);
    placeTextBox();
    textBox.focus();
    // The press that opened the box may still move focus to the stage; take it back.
    requestAnimationFrame(() => { if (textBox.parentNode && document.activeElement !== textBox) textBox.focus(); });
  };
  textBox.addEventListener('input', placeTextBox);
  textBox.addEventListener('keydown', (e) => {
    if (e.key === 'Escape') { e.preventDefault(); textBox.value = ''; commitText(); stage.focus(); }
    else if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); commitText(); stage.focus(); }
  });
  textBox.addEventListener('blur', () => commitText());
  const textFont = (size: number) => `${size}px system-ui, -apple-system, "Segoe UI", Roboto, "Noto Sans", sans-serif`;
  let committing = false;
  function commitText() {
    if (!textBox.parentNode || committing) return;
    const text = textBox.value.replace(/\s+$/, '');
    // Removing the focused box fires its blur, which would commit a second time.
    committing = true;
    try { textBox.remove(); } finally { committing = false; }
    if (!text) return;
    const lines = text.split('\n');
    const lineHeight = fontSize * 1.25;
    og.save();
    og.font = textFont(fontSize);
    const w = Math.ceil(Math.max(...lines.map((l) => og.measureText(l).width))) + 4;
    og.restore();
    const box = { x: Math.floor(textAt.x), y: Math.floor(textAt.y), w: Math.min(width() - Math.floor(textAt.x), w),
      h: Math.min(height() - Math.floor(textAt.y), Math.ceil(lineHeight * lines.length) + 2) };
    if (box.w <= 0 || box.h <= 0) return;
    const c = new OffscreenCanvas(box.w, box.h).getContext('2d')!;
    c.font = textFont(fontSize);
    c.fillStyle = colour;
    c.textBaseline = 'top';
    lines.forEach((l, i) => c.fillText(l, 1, i * lineHeight + fontSize * 0.1));
    const data = c.getImageData(0, 0, box.w, box.h).data;
    void edit(() => call<string>('imgPlace', pic().id, new Uint8Array(data.buffer), box.w, box.h, box.x, box.y, box.w, box.h));
  }

  // MARK: Crop frame and signature/stamp placement (kit ObjectLayer)
  type Placing = { kind: 'crop' } | { kind: 'mark'; bitmap: ImageBitmap; url: string };
  let placing: Placing | null = null;
  let item: Box & { id: string; keepRatio?: boolean } = { id: 'crop', x: 0, y: 0, w: 1, h: 1 };
  let aspect = 'free';
  const layer = new ObjectLayer({
    width: 1, height: 1, scale: () => scale,
    onChange: (changes, phase) => {
      const box = changes[0]?.box;
      if (!box) return;
      if (placing?.kind === 'crop') {
        const x = Math.max(0, Math.min(width() - 1, box.x)), y = Math.max(0, Math.min(height() - 1, box.y));
        Object.assign(item, { x, y, w: Math.max(1, Math.min(width() - x, box.w)), h: Math.max(1, Math.min(height() - y, box.h)) });
        if (phase === 'commit') { layer.setItems([item]); layer.select([item.id], false); }
        showCropFields();
      } else Object.assign(item, box);
    },
    onDelete: () => cancelCrop(),
  });
  layer.element.classList.add('image-layer');
  layer.element.hidden = true;
  wrap.append(layer.element);
  const showPending = (label: string, apply: () => unknown) => {
    const ok = el('button', { type: 'button', className: 'pill-button image-apply' }, icon('check'), el('span', { textContent: label }));
    const cancel = el('button', { type: 'button', className: 'text-button image-cancel', textContent: t('images.cancel') });
    ok.addEventListener('click', () => busy(ok, apply));
    cancel.addEventListener('click', () => cancelCrop());
    pending.replaceChildren(cancel, ok);
    pending.hidden = false;
  };
  const showLayer = () => {
    layer.setSize(width(), height());
    layer.setItems([item]);
    layer.select([item.id], false);
    layer.element.hidden = false;
    layer.element.dataset.kind = placing?.kind ?? '';
    layer.element.focus({ preventScroll: true });
  };
  const ratioOf = (value: string) => {
    const r = ASPECTS.find((a) => a.value === value)?.ratio ?? null;
    return r === 'original' ? width() / height() : r;
  };
  const fitAspect = () => {
    const r = ratioOf(aspect);
    item.keepRatio = r !== null;
    if (r === null) return;
    const cx = item.x + item.w / 2, cy = item.y + item.h / 2;
    let w = item.w, h = w / r;
    if (h > height()) { h = height(); w = h * r; }
    if (w > width()) { w = width(); h = w / r; }
    item.w = w; item.h = h;
    item.x = Math.max(0, Math.min(width() - w, cx - w / 2));
    item.y = Math.max(0, Math.min(height() - h, cy - h / 2));
  };
  function startCrop() {
    placing = { kind: 'crop' };
    item = { id: 'crop', x: width() * 0.1, y: height() * 0.1, w: width() * 0.8, h: height() * 0.8 };
    fitAspect();
    showLayer();
    showCropFields();
    showPending(t('images.applyCrop'), applyCrop);
  }
  const cropRect = () => {
    const x = Math.round(item.x), y = Math.round(item.y);
    return { x, y, width: Math.max(1, Math.min(width() - x, Math.round(item.w))), height: Math.max(1, Math.min(height() - y, Math.round(item.h))) };
  };
  const applyCrop = async () => {
    if (placing?.kind !== 'crop') return;
    const r = cropRect();
    endPlacing();
    await edit({ op: 'crop', ...r });
    setTool('select');
  };
  function endPlacing() {
    if (placing?.kind === 'mark') { placing.bitmap.close(); URL.revokeObjectURL(placing.url); }
    placing = null;
    layer.setItems([]);
    layer.element.hidden = true;
    layer.element.querySelectorAll('.image-mark-art').forEach((n) => n.remove());
    pending.hidden = true;
    showInspector();
  }
  function cancelCrop() {
    if (!placing) return;
    const wasCrop = placing.kind === 'crop';
    endPlacing();
    if (wasCrop && current === 'crop') { current = 'select'; for (const [k, b] of toolButtons) b.setAttribute('aria-pressed', String(k === 'select')); stage.dataset.tool = 'select'; }
  }
  const placeMark = async () => {
    commitText();
    if (placing) cancelCrop();
    const mark = await chooseMark();
    if (!mark || closed) return;
    const blob = new Blob([mark.png as BlobPart], { type: 'image/png' });
    const bitmap = await createImageBitmap(blob);
    const url = URL.createObjectURL(blob);
    if (current !== 'select') setTool('select');
    // Real size from the image's resolution (default 150 dpi), limited to half the picture.
    const dpi = pic().info.dpi?.[0] ?? 150;
    let w = (mark.widthMm / 25.4) * dpi, h = (mark.heightMm / 25.4) * dpi;
    const fit = Math.min(1, (width() * 0.5) / w, (height() * 0.5) / h);
    w *= fit; h *= fit;
    placing = { kind: 'mark', bitmap, url };
    item = { id: 'mark', x: (width() - w) / 2, y: (height() - h) / 2, w, h, keepRatio: true };
    showLayer();
    const box = layer.element.querySelector<HTMLElement>('.kit-box[data-id="mark"]');
    box?.prepend(el('img', { className: 'image-mark-art', src: url, alt: mark.title, draggable: false }));
    showPending(t('images.placeMark'), applyMark);
  };
  const applyMark = async () => {
    if (placing?.kind !== 'mark') return;
    const { bitmap } = placing;
    const box = { ...item };
    // Draw the (possibly rotated) mark at image resolution, keep the part inside the picture.
    const a = ((box.rotation ?? 0) * Math.PI) / 180;
    const bw = Math.abs(box.w * Math.cos(a)) + Math.abs(box.h * Math.sin(a));
    const bh = Math.abs(box.w * Math.sin(a)) + Math.abs(box.h * Math.cos(a));
    const cx = box.x + box.w / 2, cy = box.y + box.h / 2;
    const x0 = Math.max(0, Math.floor(cx - bw / 2)), y0 = Math.max(0, Math.floor(cy - bh / 2));
    const x1 = Math.min(width(), Math.ceil(cx + bw / 2)), y1 = Math.min(height(), Math.ceil(cy + bh / 2));
    if (x1 <= x0 || y1 <= y0) { notify(t('images.outside'), 'warn'); return; }
    const c = new OffscreenCanvas(x1 - x0, y1 - y0).getContext('2d')!;
    c.translate(cx - x0, cy - y0);
    c.rotate(a);
    c.drawImage(bitmap, -box.w / 2, -box.h / 2, box.w, box.h);
    const data = c.getImageData(0, 0, x1 - x0, y1 - y0).data;
    endPlacing();
    await edit(() => call<string>('imgPlace', pic().id, new Uint8Array(data.buffer), x1 - x0, y1 - y0, x0, y0, x1 - x0, y1 - y0));
  };

  // MARK: Inspector: picture info, crop, adjustments, markup style
  const infoBody = el('dl', { className: 'image-info' });
  const cropFields = {
    x: numberField({ value: 0, min: 0, label: 'X', unit: 'px', onChange: (v) => setCrop({ x: v }) }),
    y: numberField({ value: 0, min: 0, label: 'Y', unit: 'px', onChange: (v) => setCrop({ y: v }) }),
    w: numberField({ value: 1, min: 1, label: t('images.w'), unit: 'px', onChange: (v) => setCrop({ w: v }) }),
    h: numberField({ value: 1, min: 1, label: t('images.h'), unit: 'px', onChange: (v) => setCrop({ h: v }) }),
  };
  const setCrop = (change: Partial<Box>) => {
    if (placing?.kind !== 'crop') return;
    Object.assign(item, change);
    const r = ratioOf(aspect);
    if (r && change.w !== undefined) item.h = item.w / r;
    if (r && change.h !== undefined) item.w = item.h * r;
    item.w = Math.min(item.w, width()); item.h = Math.min(item.h, height());
    item.x = Math.max(0, Math.min(width() - item.w, item.x)); item.y = Math.max(0, Math.min(height() - item.h, item.y));
    layer.setItems([item]);
    layer.select([item.id], false);
    showCropFields();
  };
  function showCropFields() {
    const r = cropRect();
    cropFields.x.set(r.x); cropFields.y.set(r.y); cropFields.w.set(r.width); cropFields.h.set(r.height);
  }
  const aspectControl = el('select', { className: 'image-aspects', aria: { label: t('images.aspect') } },
    ...ASPECTS.map((a) => el('option', { value: a.value, textContent: a.value === 'free' ? t('images.free') : a.value === 'original' ? t('images.original') : a.value })));
  aspectControl.addEventListener('change', () => {
    aspect = aspectControl.value;
    if (placing?.kind === 'crop') { fitAspect(); layer.setItems([item]); layer.select([item.id], false); showCropFields(); }
  });
  const cropApply = el('button', { type: 'button', className: 'pill-button', textContent: t('images.applyCrop') });
  cropApply.addEventListener('click', () => busy(cropApply, applyCrop));
  const cropSection = section(t('images.crop'), [row(t('images.aspect'), aspectControl, { wide: true }),
    pair(cropFields.x, cropFields.y), pair(cropFields.w, cropFields.h), el('div', { className: 'kit-actions' }, cropApply)]);

  let settings = neutral();
  const sliders = ADJUSTMENTS.map((a) => slider({ value: a.neutral, min: a.min, max: a.max, label: t(a.label), format: 'format' in a ? a.format : undefined,
    onInput: (v) => { settings[a.key] = v; schedulePreview(); }, onChange: (v) => { settings[a.key] = v; schedulePreview(); } }));
  const adjusted = () => ADJUSTMENTS.some((a) => settings[a.key] !== a.neutral);
  const resetAdjust = () => {
    settings = neutral();
    sliders.forEach((s, i) => s.set(ADJUSTMENTS[i].neutral));
    adjustButtons();
    if (showing === 'preview') void run(paint);
  };
  const applyAdjust = async () => {
    if (!adjusted()) return;
    const values = { ...settings };
    resetAdjust();
    await edit({ op: 'adjust', ...values });
  };
  const resetButton = el('button', { type: 'button', className: 'text-button image-reset', textContent: t('images.reset') });
  const applyButton = el('button', { type: 'button', className: 'pill-button image-adjust-apply', textContent: t('images.apply') });
  resetButton.addEventListener('click', resetAdjust);
  applyButton.addEventListener('click', () => busy(applyButton, applyAdjust));
  const adjustButtons = () => { resetButton.disabled = applyButton.disabled = !adjusted(); };
  // Live preview: one request in flight; the newest settings win.
  let previewWanted = false;
  let previewBusy = false;
  const schedulePreview = () => {
    adjustButtons();
    previewWanted = true;
    if (!previewBusy) void previewLoop();
  };
  const previewLoop = async () => {
    previewBusy = true;
    while (previewWanted && !closed) {
      previewWanted = false;
      if (!adjusted()) { await run(paint); continue; }
      const p = pic();
      const side = Math.min(Math.max(width(), height()), Math.ceil(Math.max(width(), height()) * scale * devicePixelRatio), 2048);
      try {
        const data = unframe(await call<Uint8Array>('imgPreview', p.id, JSON.stringify(settings), side));
        if (closed || p !== pic() || !adjusted()) continue;
        const bitmap = await createImageBitmap(data);
        g.clearRect(0, 0, canvas.width, canvas.height);
        g.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
        bitmap.close();
        showing = 'preview';
      } catch (error) { notify(message(error), 'warn'); }
    }
    previewBusy = false;
  };
  const adjustSection = section(t('images.adjust'), [
    ...ADJUSTMENTS.map((a, i) => row(t(a.label), sliders[i], { wide: true })),
    el('div', { className: 'kit-actions' }, resetButton, applyButton)]);
  adjustSection.classList.add('image-adjust');
  const styleSection = section(t('images.markup'), [row(t('kit.colour'), colorButton({ icon: 'pen', label: t('kit.colour'), value: colour,
    onChange: (v) => { colour = v ?? colour; colourButton.set(colour); } })),
  row(t('images.width'), numberField({ value: lineWidth, min: 1, max: 100, unit: 'px', onChange: (v) => { lineWidth = v; if (current !== 'text') sizeStepper.set(v); } })),
  row(t('images.fontSize'), numberField({ value: fontSize, min: 4, max: 512, unit: 'px', onChange: (v) => { fontSize = v; if (current === 'text') sizeStepper.set(v); } }))]);
  // Provenance (AI generated, by whom, when): a badge in the status bar; a click opens Info at its Provenance part.
  const provenance = provenanceView(() => {
    ctx.showInspector?.();
    reveal(infoSection);
    requestAnimationFrame(() => provenance.element.scrollIntoView({ block: 'nearest' }));
  });
  const infoSection = section(t('images.info'), [infoBody, provenance.element]);
  const statusBar = el('div', { className: 'status-bar' }, provenance.badge, el('span', { className: 'doc-status-space' }));
  body.append(statusBar);
  const showProvenance = () => { const p = pic(); if (p) provenance.show(p.prov ?? null, p.provSaved ?? null); };
  /** Reads the provenance of `bytes` in the engine worker, once per file version; `saved` marks a newly written file. */
  const readProvenance = async (p: Pic, bytes: Uint8Array, saved = false) => {
    if (p.provOf === bytes) return;
    let next: Provenance | undefined;
    try { next = await json<Provenance>('imageProvenance', bytes); } catch { next = undefined; }
    if (closed) return;
    p.provOf = bytes;
    p.prov = next;
    // Saving re-encodes the pixels: say when the new file lost what the opened one declared, or keeps it unsigned.
    if (saved) p.provSaved = saveLoss(p.provOpened, next);
    else p.provOpened = next;
    if (p === pic()) showProvenance();
  };
  const inspector = el('div', { className: 'image-inspector' }, infoSection, cropSection, adjustSection, styleSection);
  function showInspector() {
    cropSection.hidden = placing?.kind !== 'crop';
    styleSection.hidden = !(drawing() || current === 'text');
  }

  // MARK: Resize and export dialogs
  const resizeDialog = () => new Promise<void>((resolve) => {
    const dialog = el('dialog', { className: 'dialog image-dialog image-resize', aria: { label: t('images.resize') } });
    const w0 = width(), h0 = height();
    let unit: 'px' | '%' = 'px';
    let keep = true;
    let quality = 'lanczos';
    const wField = numberField({ value: w0, min: 1, max: 16384, label: t('images.w'), unit: 'px', onChange: (v) => sync('w', v) });
    const hField = numberField({ value: h0, min: 1, max: 16384, label: t('images.h'), unit: 'px', onChange: (v) => sync('h', v) });
    let size = { w: w0, h: h0 };
    const show = () => {
      const f = unit === '%' ? (v: number, o: number) => Math.round((v / o) * 1000) / 10 : (v: number) => v;
      wField.set(f(size.w, w0)); hField.set(f(size.h, h0));
      out.textContent = `${size.w} × ${size.h} px`;
      ok.disabled = size.w < 1 || size.h < 1 || size.w > 16384 || size.h > 16384 || size.w * size.h > 16_000_000;
    };
    const sync = (which: 'w' | 'h', v: number) => {
      const px = unit === '%' ? Math.round(((which === 'w' ? w0 : h0) * v) / 100) : Math.round(v);
      if (which === 'w') { size.w = Math.max(1, px); if (keep) size.h = Math.max(1, Math.round((size.w * h0) / w0)); }
      else { size.h = Math.max(1, px); if (keep) size.w = Math.max(1, Math.round((size.h * w0) / h0)); }
      show();
    };
    const units = segmented<'px' | '%'>({ value: unit, label: t('images.units'), items: [{ value: 'px', label: 'px' }, { value: '%', label: '%' }],
      onChange: (v) => { unit = v; for (const f of [wField, hField]) f.querySelector('.kit-unit')!.textContent = v; show(); } });
    const keepBox = el('input', { type: 'checkbox', checked: true });
    keepBox.addEventListener('change', () => { keep = keepBox.checked; if (keep) sync('w', unit === '%' ? (size.w / w0) * 100 : size.w); });
    const select = el('select', { className: 'kit-select', aria: { label: t('images.resample') } },
      ...(['lanczos', 'cubic', 'linear', 'nearest'] as const).map((q) => el('option', { value: q, textContent: t(`images.q.${q}`) })));
    select.addEventListener('change', () => (quality = select.value));
    const out = el('p', { className: 'image-resize-result', dir: 'ltr' });
    const ok = el('button', { type: 'button', className: 'pill-button', textContent: t('images.resize') });
    const cancel = el('button', { type: 'button', className: 'text-button', textContent: t('images.cancel') });
    dialog.append(el('h2', { textContent: t('images.resizeTitle') }), row(t('images.units'), units), pair(wField, hField),
      el('label', { className: 'check' }, keepBox, el('span', { textContent: t('images.keepRatio') })), row(t('images.resample'), select), out,
      el('div', { className: 'dialog-actions' }, cancel, ok));
    cancel.addEventListener('click', () => dialog.close());
    ok.addEventListener('click', () => { dialog.close(); void edit({ op: 'resize', width: size.w, height: size.h, quality }); });
    dialog.addEventListener('close', () => { dialog.remove(); resolve(); });
    document.body.append(dialog);
    show();
    showAttached(dialog);
  });
  const qualityDialog = (ext: string) => new Promise<number | null>((resolve) => {
    const dialog = el('dialog', { className: 'dialog image-dialog image-quality', aria: { label: t('images.quality') } });
    let value = 90;
    const s = slider({ value, min: 1, max: 100, label: t('images.quality'), onChange: (v) => (value = v), onInput: (v) => (value = v) });
    const ok = el('button', { type: 'button', className: 'pill-button', textContent: t('editor.download') });
    const cancel = el('button', { type: 'button', className: 'text-button', textContent: t('images.cancel') });
    let result: number | null = null;
    dialog.append(el('h2', { textContent: `${ext.toUpperCase()} · ${t('images.quality')}` }), row(t('images.quality'), s, { wide: true }),
      el('div', { className: 'dialog-actions' }, cancel, ok));
    cancel.addEventListener('click', () => dialog.close());
    ok.addEventListener('click', () => { result = value; dialog.close(); });
    dialog.addEventListener('close', () => { dialog.remove(); resolve(result); });
    document.body.append(dialog);
    showAttached(dialog);
  });
  const save = (ext: string, mark: boolean, quality = 90) => run(async () => {
    commitText();
    const p = pic();
    const bytes = !p.edited && ext === p.ext ? p.bytes : await call<Uint8Array>('imgSave', p.id, ext, quality, mark);
    if (closed) return;
    if (index === 0) {
      if (!(await ctx.save(bytes, ext))) return;
    } else download(bytes, `${stem(p.name)}.${ext}`, MIME[ext] ?? 'application/octet-stream');
    if (mark) { p.info.dirty = false; changed(); void readProvenance(p, bytes, true); }
  });
  const exportAs = async (ext: string) => {
    let quality = 90;
    if (ext === 'jpeg' || ext === 'jpg') {
      const q = await qualityDialog(ext);
      if (q === null) return;
      quality = q;
    }
    await save(ext, ext === pic().ext, quality);
  };

  // MARK: Several pictures: filmstrip
  const rail = thumbRail({ count: 0, selected: 0, label: t('images.filmstrip'),
    render: (i, into) => {
      const p = pics[i];
      if (!p) return;
      void call<Uint8Array>('imgPreview', p.id, '{}', 240).then(async (data) => {
        const thumb = el('canvas', { className: 'image-thumb' });
        const d = unframe(data);
        thumb.width = d.width; thumb.height = d.height;
        thumb.getContext('2d')!.putImageData(d, 0, 0);
        into.replaceChildren(thumb);
        into.title = p.name;
      }).catch(() => {});
    },
    onSelect: (i) => select(i),
  });
  const sidebar = el('div', { className: 'image-filmstrip' }, rail);
  const select = (i: number) => run(async () => {
    if (i === index || !pics[i]) return;
    commitText();
    cancelCrop();
    resetAdjust();
    index = i;
    rail.select(i);
    await paint();
    zoom = 0;
    layout();
    update();
    changed();
  });
  const addFiles = async (files: File[]) => {
    const images = files.filter((f) => ['png', 'jpg', 'jpeg', 'bmp', 'webp', 'gif'].includes(extension(f.name)));
    if (!images.length) return;
    for (const f of images) {
      try {
        const bytes = new Uint8Array(await f.arrayBuffer());
        const id = await call<number>('imgOpen', bytes);
        const info = await json<Info>('imgInfo', id);
        if (closed) { void call('imgClose', id); return; }
        const added: Pic = { id, name: f.name, ext: extension(f.name), bytes, info, edited: false };
        pics.push(added);
        void readProvenance(added, bytes);
      } catch (error) { notify(`${f.name}: ${message(error)}`, 'warn'); }
    }
    rail.refresh(pics.length);
    rail.select(index, false);
    ctx.showSidebar(true);
    update();
    await select(pics.length - 1);
  };
  const picker = el('input', { type: 'file', multiple: true, className: 'visually-hidden', tabIndex: -1, accept: '.png,.jpg,.jpeg,.bmp,.webp,.gif' });
  picker.addEventListener('change', () => { const files = [...(picker.files ?? [])]; picker.value = ''; void addFiles(files); });
  body.append(picker);
  stage.addEventListener('dragover', (e) => { if (e.dataTransfer?.types.includes('Files')) { e.preventDefault(); e.stopPropagation(); } });
  stage.addEventListener('drop', (e) => {
    if (!e.dataTransfer?.files.length) return;
    e.preventDefault();
    e.stopPropagation();
    void addFiles([...e.dataTransfer.files]);
  });
  const closePicture = () => run(async () => {
    if (pics.length < 2) return;
    const p = pic();
    if (p.info.dirty && !(await ask(t('edit.discard', { name: p.name }), t('edit.discardButton')))) return;
    void call('imgClose', p.id);
    pics.splice(index, 1);
    index = Math.min(index, pics.length - 1);
    rail.refresh(pics.length);
    rail.select(index);
    if (pics.length < 2) ctx.showSidebar(false);
    await paint();
    zoom = 0;
    layout();
    update();
    changed();
  });

  // MARK: Toolbar, menus, keys
  const undoButton = tool('undo', t('edit.undo'), undo);
  const redoButton = tool('redo', t('edit.redo'), redo);
  const zoomLabel = el('span', { className: 'zoom-label' });
  // The status bar zoom: −, slider, +, and the percentage (a click fits the image).
  const zoomControl = statusZoom({ levels: ZOOMS, label: zoomLabel, current: () => scale * 100, set: (z) => setZoom(z),
    fit: () => setZoom(0), fitTitle: t('menu.fit') });
  zoomStatus = zoomControl;
  const zoomButton = zoomControl.element;
  const signButton = tool('signatures', t('images.sign'), placeMark);
  const resizeButton = tool('resize', t('images.resize'), resizeDialog);
  const prevButton = tool('prev', t('images.previous'), () => select(index - 1));
  const nextButton = tool('next', t('images.next'), () => select(index + 1));
  function update() {
    const p = pic();
    if (!p) return;
    undoButton.disabled = !p.info.canUndo;
    redoButton.disabled = !p.info.canRedo;
    dimensions.textContent = `${p.info.width} × ${p.info.height}`;
    position.hidden = prevButton.hidden = nextButton.hidden = pics.length < 2;
    position.textContent = `${index + 1} / ${pics.length}`;
    prevButton.disabled = index === 0;
    nextButton.disabled = index >= pics.length - 1;
    canvas.setAttribute('aria-label', p.name);
    const rows: [string, string][] = [[t('images.file'), p.name], [t('images.dimensions'), `${p.info.width} × ${p.info.height} px`],
      [t('images.format'), p.ext.toUpperCase()], ...(p.info.dpi ? [[t('images.resolution'), `${p.info.dpi[0]} dpi`] as [string, string]] : []),
      ...(p.info.deep ? [[t('images.depth'), '16 bit'] as [string, string]] : [])];
    infoBody.replaceChildren(...rows.flatMap(([k, v]) => [el('dt', { textContent: k }), el('dd', { textContent: v, dir: 'auto' })]));
    showProvenance();
    layout();
  }
  const transforms = [['rotate_left', 'images.rotateLeft', 'rotateLeft'], ['rotate', 'images.rotate', 'refresh'],
    ['flip', 'images.flip', 'flip'], ['flip_vertical', 'images.flipVertical', 'flipV']] as const;
  const transformButtons = transforms.map(([op, key, ic]) => {
    const b = tool(ic === 'rotateLeft' || ic === 'flipV' ? (ic === 'flipV' ? 'flip' : 'refresh') : ic, t(key), () => edit({ op }));
    if (ic === 'rotateLeft') b.classList.add('mirror');
    if (ic === 'flipV') b.classList.add('turn');
    return b;
  });
  const imageMenu = (): MenuItem[] => [
    ...transforms.map(([op, key]) => ({ label: t(key), run: () => edit({ op }) })),
    SEP,
    { label: t('images.crop'), icon: 'crop', run: () => setTool('crop') },
    { label: `${t('images.resize')}…`, icon: 'resize', run: resizeDialog },
    { label: t('images.adjust'), icon: 'adjust', run: () => adjustSection.scrollIntoView({ block: 'nearest' }) },
    { label: `${t('images.sign')}…`, icon: 'signatures', run: placeMark },
    SEP,
    { label: `${t('images.addImages')}…`, icon: 'folder', gesture: true, run: () => picker.click() },
    ...(pics.length > 1 ? [{ label: t('images.closeImage'), icon: 'close', run: closePicture }] : []),
  ];
  const viewMenu = (): MenuItem[] => [
    { label: t('menu.zoomIn'), icon: 'zoomIn', shortcut: shortcut('+'), run: () => stepZoom(1) },
    { label: t('menu.zoomOut'), icon: 'zoomOut', shortcut: shortcut('−'), run: () => stepZoom(-1) },
    { label: t('menu.fit'), checked: zoom === 0, radio: true, run: () => setZoom(0) },
    { label: t('menu.actualSize'), checked: zoom === 100, radio: true, shortcut: shortcut('0'), run: () => setZoom(100) },
    ...(pics.length > 1 ? [SEP, { label: t('images.previous'), disabled: index === 0, run: () => select(index - 1) },
      { label: t('images.next'), disabled: index >= pics.length - 1, run: () => select(index + 1) }] : []),
  ];
  const editMenu = (): MenuItem[] => [
    { label: t('edit.undo'), icon: 'undo', shortcut: shortcut('Z'), run: undo, disabled: !pic()?.info.canUndo },
    { label: t('edit.redo'), icon: 'redo', shortcut: MAC ? '⇧⌘Z' : 'Ctrl+Y', run: redo, disabled: !pic()?.info.canRedo },
  ];
  const keys: Record<string, ToolId> = { v: 'select', h: 'select', c: 'crop', p: 'pen', g: 'highlighter', l: 'line', a: 'arrow', r: 'rect', o: 'ellipse', t: 'text', e: 'eraser' };
  const keydown = (e: KeyboardEvent) => {
    if (e.key === 'Escape') {
      if (gesture) cancelGesture(); else if (placing) cancelCrop(); else if (current !== 'select') setTool('select');
      e.preventDefault();
    } else if (e.key === 'Enter' && placing) {
      e.preventDefault();
      void (placing.kind === 'crop' ? applyCrop() : applyMark());
    } else if ((e.key === 'ArrowRight' || e.key === 'ArrowLeft') && !placing && pics.length > 1) {
      e.preventDefault();
      void select(index + ((e.key === 'ArrowRight') !== (document.documentElement.dir === 'rtl') ? 1 : -1));
    } else if (e.key === ' ' && !spaceDown) {
      spaceDown = true;
      stage.classList.add('space');
      e.preventDefault();
    } else if (!e.altKey && keys[e.key.toLowerCase()] && !placing) {
      setTool(keys[e.key.toLowerCase()]);
    }
  };
  const keyup = (e: KeyboardEvent) => { if (e.key === ' ') { spaceDown = false; stage.classList.remove('space'); } };
  const zoomKeys = (e: KeyboardEvent) => {
    if (!(MAC ? e.metaKey : e.ctrlKey) || e.altKey || closed || !stage.isConnected || stage.closest('[hidden]')) return;
    if (document.querySelector('dialog:modal')) return;
    if (e.key === '=' || e.key === '+') stepZoom(1);
    else if (e.key === '-') stepZoom(-1);
    else if (e.key === '0') setZoom(100);
    else return;
    e.preventDefault();
  };
  document.addEventListener('keydown', zoomKeys);
  document.addEventListener('keyup', keyup);

  // MARK: Open the first picture
  const dispose = () => {
    closed = true;
    document.removeEventListener('keydown', zoomKeys);
    document.removeEventListener('keyup', keyup);
    if (placing?.kind === 'mark') { placing.bitmap.close(); URL.revokeObjectURL(placing.url); }
    for (const p of pics) void call('imgClose', p.id);
  };
  const first = await call<number>('imgOpen', ctx.file.bytes);
  try {
    pics.push({ id: first, name: ctx.file.name, ext: ctx.kind, bytes: ctx.file.bytes, info: await json<Info>('imgInfo', first), edited: false });
    void readProvenance(pics[0], ctx.file.bytes);
    rail.refresh(1);
    await paint();
  } catch (error) { dispose(); throw error; }
  setTool('select');
  adjustButtons();
  update();
  // The filmstrip appears once a second picture is added (Image ▸ Add images…, or dropping files).
  ctx.showSidebar(false);
  requestAnimationFrame(layout);

  return {
    assistantState: () => ({ dimensions: dimensions.textContent, zoom: zoom === 0 ? 'fit' : zoom, actualSize: zoom === 100, tool: current,
      images: pics.length, current: index + 1, edited: pic().edited, provenance: provenance.badge.hidden ? null : provenance.badge.textContent, dirty: pic().info.dirty, canUndo: pic().info.canUndo, canRedo: pic().info.canRedo }),
    assistantActions: () => [
      ...transforms.map(([id, key]) => ({ id, label: t(key), run: () => edit({ op: id }) })),
      { id: 'undo', label: t('edit.undo'), disabled: undoButton.disabled, run: undo },
      { id: 'redo', label: t('edit.redo'), disabled: redoButton.disabled, run: redo },
      { id: 'actual_size', label: t('menu.actualSize'), run: () => setZoom(zoom === 100 ? 0 : 100) },
      { id: 'resize', label: t('images.resize'), value: 'Width and height in pixels, e.g. 800x600', run: (v?: string) => {
        const m = /^\s*(\d+)\s*[x×, ]\s*(\d+)\s*$/.exec(v ?? '');
        if (!m) throw new Error('Give the size as WIDTHxHEIGHT in pixels.');
        return edit({ op: 'resize', width: Number(m[1]), height: Number(m[2]), quality: 'lanczos' });
      } },
      { id: 'crop', label: t('images.crop'), value: 'x,y,width,height in pixels', run: (v?: string) => {
        const n = (v ?? '').split(/[\s,]+/).filter(Boolean).map(Number);
        if (n.length !== 4 || n.some((x) => !Number.isInteger(x) || x < 0)) throw new Error('Give the crop as x,y,width,height in pixels.');
        return edit({ op: 'crop', x: n[0], y: n[1], width: n[2], height: n[3] });
      } },
      { id: 'add_text', label: t('images.text'), value: 'Text to write in the top-left corner', run: (v?: string) => {
        if (!v?.trim()) throw new Error('Give the text to write.');
        return edit({ op: 'text', x: Math.round(width() * 0.03), y: Math.round(height() * 0.03), size: Math.max(12, Math.round(height() / 16)), text: v, color: rgb(colour) });
      } },
    ],
    body, sidebar, inspector,
    toolbar: [prevButton, position, nextButton, 'sep', ...toolDefs.map((d) => toolButtons.get(d.id)!), signButton, 'sep', colourButton, sizeStepper, 'sep',
      ...transformButtons, resizeButton, 'sep', undoButton, redoButton, 'sep',
      dimensions, zoomButton],
    menus: [{ label: t('menu.edit'), items: editMenu }, { label: t('menu.view'), items: viewMenu }, { label: t('images.image'), items: imageMenu }],
    fileItems: [{ label: `${t('images.addImages')}…`, icon: 'folder', gesture: true, run: () => picker.click() }],
    exports: formats.map((ext) => ({ ext, label: ext.toUpperCase() + (ext === 'webp' ? ` (${t('images.lossless')})` : ''), run: () => exportAs(ext) })),
    download: async () => { await save(pic().ext, true); },
    undo, redo, keydown,
    dirty: () => pics.some((p) => p.info.dirty), edited: () => pics.some((p) => p.edited), dispose,
  };
}
