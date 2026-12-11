// The web counterpart of the macOS apps' editing controls (DESIGN.md "Web kit"): inspector sections and fields, segmented
// choices, steppers, colour buttons with a palette, a thumbnail rail with drag-to-reorder and an object layer that
// selects, moves, resizes and rotates things drawn on a canvas. Apps compose these; they never style their own.
import { el, type Child } from '../dom';
import { t } from '../i18n';
import { icon } from '../icons';
import { closeMenus } from './ui';
import { rtl } from './util';

// MARK: - Inspector

/** A titled inspector section; `collapsed` sections show only the header until clicked. */
export function section(title: string, children: Child[], options: { collapsed?: boolean; actions?: HTMLElement[] } = {}): HTMLElement {
  const body = el('div', { className: 'kit-section-body' }, ...children);
  const header = el('button', { type: 'button', className: 'kit-section-header', aria: { expanded: String(!options.collapsed) } },
    icon('down', 'icon small chevron'), el('span', { textContent: title }));
  const node = el('section', { className: `kit-section${options.collapsed ? ' collapsed' : ''}` },
    el('div', { className: 'kit-section-head' }, header, ...(options.actions ?? [])), body);
  header.addEventListener('click', () => {
    const collapsed = node.classList.toggle('collapsed');
    header.setAttribute('aria-expanded', String(!collapsed));
  });
  return node;
}

/** Brings an inspector section into view: the inspector chooses its tab and expands it (Page Setup…, Review). */
export function reveal(node: HTMLElement) {
  const target = node.classList.contains('kit-section') ? node : node.querySelector<HTMLElement>('.kit-section') ?? node;
  target.classList.remove('collapsed');
  target.querySelector('.kit-section-header')?.setAttribute('aria-expanded', 'true');
  target.dispatchEvent(new CustomEvent('kit-reveal', { bubbles: true }));
}

/** A label and its control on one inspector line (`wide` puts the control under the label). */
export function row(label: string, control: Child, options: { wide?: boolean; hint?: string } = {}): HTMLElement {
  return el('label', { className: `kit-row${options.wide ? ' wide' : ''}`, title: options.hint ?? '' },
    el('span', { className: 'kit-label', textContent: label }), control);
}

/** Several controls side by side in one inspector line (X and Y, W and H…). */
export function pair(...controls: HTMLElement[]): HTMLElement {
  return el('div', { className: 'kit-pair' }, ...controls);
}

export type NumberField = HTMLElement & { set(value: number): void; value(): number };

/** A number with an optional unit and short label; arrows step, Shift steps ×10, Enter or blur commits. */
export function numberField(options: { value: number; min?: number; max?: number; step?: number; unit?: string; label?: string;
  digits?: number; onChange: (value: number) => void }): NumberField {
  const step = options.step ?? 1;
  const digits = options.digits ?? (step < 1 ? Math.max(1, -Math.floor(Math.log10(step))) : 0);
  const input = el('input', { className: 'kit-number', inputMode: 'decimal', spellcheck: false, aria: { label: options.label ?? '' } });
  let current = options.value;
  const clamp = (v: number) => Math.min(options.max ?? Infinity, Math.max(options.min ?? -Infinity, v));
  const show = () => (input.value = Number(current.toFixed(digits)).toString());
  const commit = (v: number) => {
    if (!Number.isFinite(v)) return show();
    const next = clamp(Number(v.toFixed(digits)));
    const changed = next !== current;
    current = next;
    show();
    if (changed) options.onChange(current);
  };
  input.addEventListener('change', () => commit(Number(input.value.replace(',', '.').replace('−', '-'))));
  input.addEventListener('keydown', (e) => {
    if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
      e.preventDefault();
      commit(current + (e.key === 'ArrowUp' ? 1 : -1) * step * (e.shiftKey ? 10 : 1));
    } else if (e.key === 'Enter') {
      commit(Number(input.value.replace(',', '.').replace('−', '-')));
    }
  });
  show();
  const node = el('span', { className: 'kit-number-field' },
    options.label ? el('span', { className: 'kit-number-label', textContent: options.label }) : null,
    input, options.unit ? el('span', { className: 'kit-unit', textContent: options.unit }) : null) as unknown as NumberField;
  node.set = (v: number) => { current = clamp(v); if (document.activeElement !== input) show(); };
  node.value = () => current;
  return node;
}

/** "− 12 +": a compact size stepper for the tool strip. */
export function stepper(options: { value: number; min: number; max: number; step?: number; label: string; onChange: (value: number) => void }) {
  const field = numberField({ value: options.value, min: options.min, max: options.max, step: options.step ?? 1, label: options.label, onChange: options.onChange });
  const nudge = (d: number) => {
    const next = Math.min(options.max, Math.max(options.min, field.value() + d * (options.step ?? 1)));
    field.set(next);
    options.onChange(next);
  };
  const minus = el('button', { type: 'button', className: 'tool', title: options.label + ' −', aria: { label: options.label + ' −' } }, icon('minus'));
  const plus = el('button', { type: 'button', className: 'tool', title: options.label + ' +', aria: { label: options.label + ' +' } }, icon('plus'));
  minus.addEventListener('click', () => nudge(-1));
  plus.addEventListener('click', () => nudge(1));
  const node = el('span', { className: 'kit-stepper' }, minus, field, plus);
  return Object.assign(node, { set: field.set, value: field.value });
}

/** A slider with its value shown beside it. */
export function slider(options: { value: number; min: number; max: number; step?: number; label: string; format?: (v: number) => string;
  onInput?: (value: number) => void; onChange: (value: number) => void }) {
  const input = el('input', { type: 'range', className: 'kit-slider', min: String(options.min), max: String(options.max),
    step: String(options.step ?? 1), value: String(options.value), aria: { label: options.label } });
  const out = el('output', { className: 'kit-slider-value' });
  const show = () => (out.textContent = (options.format ?? String)(Number(input.value)));
  input.addEventListener('input', () => { show(); options.onInput?.(Number(input.value)); });
  input.addEventListener('change', () => options.onChange(Number(input.value)));
  show();
  const node = el('span', { className: 'kit-slider-field' }, input, out);
  return Object.assign(node, { set: (v: number) => { input.value = String(v); show(); } });
}

/** One choice out of a few, as a segmented control; options may show an icon instead of text. */
export function segmented<V extends string>(options: { value: V; label: string; items: { value: V; label: string; icon?: string }[];
  onChange: (value: V) => void }) {
  const node = el('div', { className: 'kit-segmented', role: 'radiogroup', aria: { label: options.label } });
  let value = options.value;
  const buttons = options.items.map((item) => {
    const b = el('button', { type: 'button', role: 'radio', title: item.label, aria: { label: item.label } },
      item.icon ? icon(item.icon) : item.label);
    b.addEventListener('click', () => { set(item.value); options.onChange(item.value); });
    b.addEventListener('keydown', (e) => {
      const keys = rtl() ? ['ArrowLeft', 'ArrowRight'] : ['ArrowRight', 'ArrowLeft'];
      const d = e.key === keys[0] ? 1 : e.key === keys[1] ? -1 : 0;
      if (!d) return;
      e.preventDefault();
      const i = (options.items.findIndex((x) => x.value === value) + d + options.items.length) % options.items.length;
      set(options.items[i].value);
      options.onChange(value);
      buttons[i].focus();
    });
    return b;
  });
  const set = (v: V) => {
    value = v;
    options.items.forEach((item, i) => {
      buttons[i].setAttribute('aria-checked', String(item.value === v));
      buttons[i].tabIndex = item.value === v ? 0 : -1;
    });
  };
  node.append(...buttons);
  set(value);
  return Object.assign(node, { set });
}

// MARK: - Colours

/** The curated palette every colour button offers (rows of hue, light to dark), as in the macOS apps. */
export const PALETTE = [
  '#000000', '#434343', '#666666', '#999999', '#cccccc', '#efefef', '#ffffff',
  '#d81e35', '#e5671a', '#f2b51b', '#0e8a4a', '#0b8fa6', '#1659d6', '#6a2bd9',
  '#f4a3ad', '#f7c09c', '#fae29a', '#a7dcbd', '#9fd8e1', '#a9c4f2', '#cbb4f2',
  '#8e1236', '#9a3d0a', '#8a6200', '#06532b', '#055866', '#0b357f', '#3f1785',
];

/** Opens the palette under `anchor`; resolves with the chosen colour, null for "No colour", undefined when dismissed. */
export function pickColor(anchor: HTMLElement, current: string | null, options: { allowNone?: boolean } = {}): Promise<string | null | undefined> {
  return new Promise((resolve) => {
    closeMenus();
    const pop = el('div', { className: 'kit-palette menu', role: 'dialog', aria: { label: t('kit.colour') } });
    let done = false;
    const finish = (value: string | null | undefined) => {
      if (done) return;
      done = true;
      pop.remove();
      document.removeEventListener('pointerdown', outside, true);
      document.removeEventListener('keydown', key, true);
      anchor.focus();
      resolve(value);
    };
    const grid = el('div', { className: 'kit-swatches' }, ...PALETTE.map((c) => {
      const b = el('button', { type: 'button', className: 'kit-swatch', title: c, aria: { label: c, pressed: String(c === current?.toLowerCase()) } });
      b.style.background = c;
      b.addEventListener('click', () => finish(c));
      return b;
    }));
    const custom = el('input', { type: 'color', className: 'kit-custom-colour', value: current && /^#[0-9a-f]{6}$/i.test(current) ? current : '#000000' });
    custom.addEventListener('change', () => finish(custom.value));
    pop.append(grid, el('div', { className: 'kit-palette-actions' },
      options.allowNone ? (() => {
        const none = el('button', { type: 'button', className: 'text-button', textContent: t('kit.noColour') });
        none.addEventListener('click', () => finish(null));
        return none;
      })() : null,
      el('label', { className: 'text-button kit-more-colours' }, el('span', { textContent: t('kit.moreColours') }), custom)));
    document.body.append(pop);
    const r = anchor.getBoundingClientRect();
    const w = pop.offsetWidth, h = pop.offsetHeight;
    pop.style.left = `${Math.max(8, Math.min(innerWidth - w - 8, rtl() ? r.right - w : r.left))}px`;
    pop.style.top = `${r.bottom + 4 + h > innerHeight ? Math.max(8, r.top - h - 4) : r.bottom + 4}px`;
    (pop.querySelector('[aria-pressed="true"]') as HTMLElement ?? grid.firstElementChild as HTMLElement).focus();
    const outside = (e: PointerEvent) => { if (!pop.contains(e.target as Node) && e.target !== anchor) finish(undefined); };
    const key = (e: KeyboardEvent) => {
      if (e.key === 'Escape') { e.preventDefault(); finish(undefined); return; }
      const keys = ['ArrowRight', 'ArrowLeft', 'ArrowDown', 'ArrowUp'];
      const i = keys.indexOf(e.key);
      const swatches = [...grid.children] as HTMLElement[];
      const at = swatches.indexOf(document.activeElement as HTMLElement);
      if (i < 0 || at < 0) return;
      e.preventDefault();
      const d = [rtl() ? -1 : 1, rtl() ? 1 : -1, 7, -7][i];
      swatches[(at + d + swatches.length) % swatches.length].focus();
    };
    document.addEventListener('pointerdown', outside, true);
    document.addEventListener('keydown', key, true);
  });
}

/** An icon over a bar of the current colour (text colour, fill, highlight…); a click opens the palette. */
export function colorButton(options: { icon: string; label: string; value: string | null; allowNone?: boolean;
  onChange: (value: string | null) => void; className?: string }) {
  const bar = el('span', { className: 'kit-colour-bar' });
  const b = el('button', { type: 'button', className: `tool kit-colour-button ${options.className ?? ''}`, title: options.label,
    aria: { label: options.label, haspopup: 'dialog' } }, icon(options.icon), bar);
  let value = options.value;
  const show = () => {
    bar.style.background = value ?? 'transparent';
    bar.classList.toggle('none', !value);
  };
  b.addEventListener('click', async () => {
    const chosen = await pickColor(b, value, { allowNone: options.allowNone });
    if (chosen === undefined) return;
    value = chosen;
    show();
    options.onChange(value);
  });
  show();
  return Object.assign(b, { set: (v: string | null) => { value = v; show(); } });
}

/** A swatch-sized colour well for inspector rows (fill, stroke); same palette. */
export function colorWell(options: { label: string; value: string | null; allowNone?: boolean; onChange: (value: string | null) => void }) {
  const b = el('button', { type: 'button', className: 'kit-well', title: options.label, aria: { label: options.label, haspopup: 'dialog' } });
  let value = options.value;
  const show = () => {
    b.style.setProperty('--well', value ?? 'transparent');
    b.classList.toggle('none', !value);
  };
  b.addEventListener('click', async () => {
    const chosen = await pickColor(b, value, { allowNone: options.allowNone });
    if (chosen === undefined) return;
    value = chosen;
    show();
    options.onChange(value);
  });
  show();
  return Object.assign(b, { set: (v: string | null) => { value = v; show(); } });
}

// MARK: - Thumbnail rail

export type Rail = HTMLElement & { select(index: number, scroll?: boolean): void; refresh(count?: number): void; redraw(index: number): void };

/** Pages or slides down the side: click selects, drag or Alt+↑/↓ reorders (when `onMove` is given), numbers below. */
export function thumbRail(options: { count: number; selected: number; label: string; aspect?: number;
  render: (index: number, into: HTMLElement) => void; onSelect: (index: number) => void; onMove?: (from: number, to: number) => void;
  menu?: (index: number, anchor: HTMLElement) => void }): Rail {
  const list = el('ol', { className: 'kit-rail', role: 'listbox', aria: { label: options.label } }) as unknown as Rail;
  let count = options.count;
  let selected = options.selected;
  let dragFrom = -1;
  const thumbs: HTMLElement[] = [];
  const build = () => {
    thumbs.length = 0;
    list.replaceChildren(...Array.from({ length: count }, (_, i) => {
      const frame = el('div', { className: 'kit-thumb-frame' });
      if (options.aspect) frame.style.aspectRatio = String(options.aspect);
      const item = el('li', { className: 'kit-thumb', role: 'option', tabIndex: -1, draggable: !!options.onMove,
        aria: { label: `${options.label} ${i + 1}` } }, frame, el('span', { className: 'kit-thumb-number', textContent: String(i + 1) }));
      item.addEventListener('click', () => { list.select(i); options.onSelect(i); });
      item.addEventListener('contextmenu', (e) => { if (options.menu) { e.preventDefault(); options.menu(i, item); } });
      if (options.onMove) {
        item.addEventListener('dragstart', (e) => { dragFrom = i; e.dataTransfer?.setData('text/plain', String(i)); item.classList.add('dragging'); });
        item.addEventListener('dragend', () => { dragFrom = -1; item.classList.remove('dragging'); clearDrop(); });
        item.addEventListener('dragover', (e) => {
          if (dragFrom < 0) return;
          e.preventDefault();
          const r = item.getBoundingClientRect();
          clearDrop();
          item.classList.add(e.clientY < r.top + r.height / 2 ? 'drop-before' : 'drop-after');
        });
        item.addEventListener('drop', (e) => {
          if (dragFrom < 0) return;
          e.preventDefault();
          const r = item.getBoundingClientRect();
          let to = e.clientY < r.top + r.height / 2 ? i : i + 1;
          if (to > dragFrom) to -= 1;
          clearDrop();
          if (to !== dragFrom) options.onMove!(dragFrom, to);
        });
      }
      thumbs.push(item);
      observer.observe(item);
      return item;
    }));
    paint();
  };
  const clearDrop = () => thumbs.forEach((x) => x.classList.remove('drop-before', 'drop-after'));
  const drawn = new Set<number>();
  // Thumbnails draw when they scroll into view, so a 500-page PDF does not render 500 pages at once.
  const observer = new IntersectionObserver((entries) => {
    for (const entry of entries) {
      const i = thumbs.indexOf(entry.target as HTMLElement);
      if (entry.isIntersecting && i >= 0 && !drawn.has(i)) {
        drawn.add(i);
        options.render(i, entry.target.firstElementChild as HTMLElement);
      }
    }
  }, { root: null, rootMargin: '400px 0px' });
  const paint = () => thumbs.forEach((x, i) => {
    x.setAttribute('aria-selected', String(i === selected));
    x.tabIndex = i === selected ? 0 : -1;
  });
  list.addEventListener('keydown', (e) => {
    const d = e.key === 'ArrowDown' ? 1 : e.key === 'ArrowUp' ? -1 : 0;
    if (e.key === 'Home' || e.key === 'End') {
      e.preventDefault();
      const i = e.key === 'Home' ? 0 : count - 1;
      list.select(i, true); thumbs[i]?.focus(); options.onSelect(i);
      return;
    }
    if (!d) return;
    e.preventDefault();
    const to = Math.max(0, Math.min(count - 1, selected + d));
    if (e.altKey && options.onMove) {
      if (to !== selected) options.onMove(selected, to);
      return;
    }
    list.select(to, true);
    thumbs[to]?.focus();
    options.onSelect(to);
  });
  list.select = (index: number, scroll = true) => {
    selected = index;
    paint();
    if (scroll) thumbs[index]?.scrollIntoView({ block: 'nearest' });
  };
  list.refresh = (next = count) => {
    count = next;
    selected = Math.min(selected, count - 1);
    drawn.clear();
    observer.disconnect();
    build();
  };
  list.redraw = (index: number) => {
    const frame = thumbs[index]?.firstElementChild as HTMLElement | undefined;
    if (frame && drawn.has(index)) options.render(index, frame);
  };
  build();
  return list;
}

// MARK: - Object layer

export type Box = { x: number; y: number; w: number; h: number; rotation?: number };
export type LayerItem = Box & { id: string; locked?: boolean; keepRatio?: boolean; label?: string };
export type ChangePhase = 'preview' | 'commit';

const HANDLES = ['nw', 'n', 'ne', 'e', 'se', 's', 'sw', 'w'] as const;
type Handle = (typeof HANDLES)[number] | 'move' | 'rotate';

/**
 * Selection boxes over a canvas whose content the app draws itself. Items live in content units (mm, points,
 * pixels); `scale` converts them to CSS pixels. Click selects (Shift adds), dragging moves, handles resize (Shift keeps
 * proportions), the top knob rotates (Shift snaps to 15°), arrows nudge (Shift ×10), Delete removes. Edges and centres
 * snap to the other items and to the canvas, with guides. The app gets `preview` changes while dragging and one
 * `commit` at the end, so its undo history records one step per gesture.
 */
export class ObjectLayer {
  readonly element = el('div', { className: 'kit-layer', tabIndex: 0, role: 'application', aria: { roledescription: 'canvas' } });
  private items: LayerItem[] = [];
  private selected: string[] = [];
  private boxes = new Map<string, HTMLElement>();
  private guides = el('div', { className: 'kit-guides' });

  constructor(private options: {
    width: number; height: number; scale: () => number; nudge?: number; snap?: number;
    onSelect?: (ids: string[]) => void;
    onChange: (changes: { id: string; box: Box }[], phase: ChangePhase) => void;
    onDelete?: (ids: string[]) => void;
    onOpen?: (id: string) => void;
    /** A press on empty canvas (for tools that draw new items); return true when handled. */
    onBackground?: (point: { x: number; y: number }, e: PointerEvent) => boolean;
  }) {
    this.element.append(this.guides);
    this.element.addEventListener('pointerdown', (e) => this.press(e));
    this.element.addEventListener('keydown', (e) => this.key(e));
    // A press on a box captures the pointer, so the double click that follows targets the layer itself: find the
    // box under the pointer instead of trusting the event target.
    this.element.addEventListener('dblclick', (e) => {
      const hit = (e.target as HTMLElement).closest<HTMLElement>('.kit-box')
        ?? document.elementsFromPoint(e.clientX, e.clientY).find((n): n is HTMLElement =>
          n instanceof HTMLElement && n.classList.contains('kit-box') && this.element.contains(n));
      const id = hit?.dataset.id;
      if (id) this.options.onOpen?.(id);
    });
  }

  setSize(width: number, height: number) { this.options.width = width; this.options.height = height; this.layout(); }

  setItems(items: LayerItem[]) {
    this.items = items;
    this.selected = this.selected.filter((id) => items.some((i) => i.id === id));
    this.layout();
  }

  select(ids: string[], announce = true) {
    this.selected = ids.filter((id) => this.items.some((i) => i.id === id));
    this.layout();
    if (announce) this.options.onSelect?.(this.selected);
  }

  selection(): string[] { return [...this.selected]; }

  /** Content coordinates of a pointer event. */
  point(e: { clientX: number; clientY: number }) {
    const r = this.element.getBoundingClientRect();
    const s = this.options.scale();
    return { x: (e.clientX - r.left) / s, y: (e.clientY - r.top) / s };
  }

  layout() {
    const s = this.options.scale();
    this.element.style.width = `${this.options.width * s}px`;
    this.element.style.height = `${this.options.height * s}px`;
    for (const [id, box] of this.boxes) if (!this.items.some((i) => i.id === id)) { box.remove(); this.boxes.delete(id); }
    for (const item of this.items) {
      let box = this.boxes.get(item.id);
      if (!box) {
        box = el('div', { className: 'kit-box', dataset: { id: item.id }, title: item.label ?? '' },
          ...HANDLES.map((h) => el('span', { className: `kit-handle ${h}`, dataset: { handle: h } })),
          el('span', { className: 'kit-handle rotate', dataset: { handle: 'rotate' } }));
        this.boxes.set(item.id, box);
        this.element.insertBefore(box, this.guides);
      }
      const on = this.selected.includes(item.id);
      box.classList.toggle('selected', on);
      box.classList.toggle('locked', !!item.locked);
      box.classList.toggle('single', on && this.selected.length === 1 && !item.locked);
      box.style.left = `${item.x * s}px`;
      box.style.top = `${item.y * s}px`;
      box.style.width = `${Math.max(1, item.w * s)}px`;
      box.style.height = `${Math.max(1, item.h * s)}px`;
      box.style.transform = item.rotation ? `rotate(${item.rotation}deg)` : '';
    }
  }

  private press(e: PointerEvent) {
    if (e.button !== 0) return;
    const target = e.target as HTMLElement;
    const boxEl = target.closest<HTMLElement>('.kit-box');
    const start = this.point(e);
    if (!boxEl) {
      if (this.options.onBackground?.(start, e)) return;
      if (!e.shiftKey) this.select([]);
      return;
    }
    const id = boxEl.dataset.id!;
    const handle = (target.dataset.handle as Handle | undefined) ?? 'move';
    if (e.shiftKey && handle === 'move') {
      this.select(this.selected.includes(id) ? this.selected.filter((x) => x !== id) : [...this.selected, id]);
      return;
    }
    if (!this.selected.includes(id)) this.select([id]);
    const moving = this.items.filter((i) => this.selected.includes(i.id) && !i.locked);
    if (!moving.length) return;
    e.preventDefault();
    this.element.focus({ preventScroll: true });
    this.element.setPointerCapture(e.pointerId);
    const origin = new Map(moving.map((i) => [i.id, { x: i.x, y: i.y, w: i.w, h: i.h, rotation: i.rotation ?? 0 }]));
    let changed = false;
    const move = (ev: PointerEvent) => {
      const p = this.point(ev);
      const dx = p.x - start.x, dy = p.y - start.y;
      if (!changed && Math.hypot(dx, dy) * this.options.scale() < 3) return;
      changed = true;
      const changes = moving.map((item) => {
        const o = origin.get(item.id)!;
        let box: Box;
        if (handle === 'move') box = { ...o, x: o.x + dx, y: o.y + dy };
        else if (handle === 'rotate') {
          const cx = o.x + o.w / 2, cy = o.y + o.h / 2;
          let angle = (Math.atan2(p.y - cy, p.x - cx) * 180) / Math.PI + 90;
          if (ev.shiftKey) angle = Math.round(angle / 15) * 15;
          angle = ((Math.round(angle * 10) / 10 + 540) % 360) - 180;
          box = { ...o, rotation: angle };
        } else box = resize(o, handle, dx, dy, ev.shiftKey || !!item.keepRatio);
        return { id: item.id, box };
      });
      if (handle !== 'rotate') this.snap(changes, handle);
      for (const c of changes) Object.assign(this.items.find((i) => i.id === c.id)!, c.box);
      this.layout();
      this.options.onChange(changes, 'preview');
    };
    const up = () => {
      this.element.removeEventListener('pointermove', move);
      this.element.removeEventListener('pointerup', up);
      this.element.removeEventListener('pointercancel', up);
      this.guides.replaceChildren();
      // The host may replace the items while the pointer is down (an async re-render); report the current ones.
      const now = moving.map((m) => this.items.find((i) => i.id === m.id) ?? m);
      if (changed) this.options.onChange(now.map((i) => ({ id: i.id, box: { x: i.x, y: i.y, w: i.w, h: i.h, rotation: i.rotation } })), 'commit');
    };
    this.element.addEventListener('pointermove', move);
    this.element.addEventListener('pointerup', up);
    this.element.addEventListener('pointercancel', up);
  }

  /** Moves a dragged selection (or the dragged edge) onto nearby edges and centres; draws the guides used. */
  private snap(changes: { id: string; box: Box }[], handle: Handle) {
    const tolerance = (this.options.snap ?? 6) / this.options.scale();
    const others = this.items.filter((i) => !changes.some((c) => c.id === i.id) && !i.rotation);
    const xs = [0, this.options.width / 2, this.options.width, ...others.flatMap((o) => [o.x, o.x + o.w / 2, o.x + o.w])];
    const ys = [0, this.options.height / 2, this.options.height, ...others.flatMap((o) => [o.y, o.y + o.h / 2, o.y + o.h])];
    const bounds = changes.reduce((b, c) => ({
      x0: Math.min(b.x0, c.box.x), y0: Math.min(b.y0, c.box.y), x1: Math.max(b.x1, c.box.x + c.box.w), y1: Math.max(b.y1, c.box.y + c.box.h),
    }), { x0: Infinity, y0: Infinity, x1: -Infinity, y1: -Infinity });
    const near = (values: number[], targets: number[]) => {
      let best: { d: number; at: number } | null = null;
      for (const v of values) for (const tgt of targets) {
        const d = tgt - v;
        if (Math.abs(d) <= tolerance && (!best || Math.abs(d) < Math.abs(best.d))) best = { d, at: tgt };
      }
      return best;
    };
    const guides: HTMLElement[] = [];
    const s = this.options.scale();
    const cand = (lo: number, hi: number, h: string, edges: [string, string]) =>
      handle === 'move' ? [lo, (lo + hi) / 2, hi] : h.includes(edges[0]) ? [lo] : h.includes(edges[1]) ? [hi] : [];
    const sx = near(cand(bounds.x0, bounds.x1, handle, ['w', 'e']), xs);
    const sy = near(cand(bounds.y0, bounds.y1, handle, ['n', 's']), ys);
    for (const c of changes) {
      if (sx) {
        if (handle === 'move') c.box.x += sx.d;
        else if (handle.includes('w')) { c.box.x += sx.d; c.box.w -= sx.d; } else c.box.w += sx.d;
      }
      if (sy) {
        if (handle === 'move') c.box.y += sy.d;
        else if (handle.includes('n')) { c.box.y += sy.d; c.box.h -= sy.d; } else c.box.h += sy.d;
      }
    }
    if (sx) { const g = el('span', { className: 'kit-guide v' }); g.style.left = `${sx.at * s}px`; guides.push(g); }
    if (sy) { const g = el('span', { className: 'kit-guide h' }); g.style.top = `${sy.at * s}px`; guides.push(g); }
    this.guides.replaceChildren(...guides);
  }

  private key(e: KeyboardEvent) {
    if (!this.selected.length || (e.target as HTMLElement).closest('input, textarea, [contenteditable="true"]')) return;
    if (e.key === 'Delete' || e.key === 'Backspace') {
      e.preventDefault();
      this.options.onDelete?.(this.selected);
      return;
    }
    if (e.key === 'Escape') { this.select([]); return; }
    const step = (this.options.nudge ?? 1) * (e.shiftKey ? 10 : 1);
    const d = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, -step], ArrowDown: [0, step] }[e.key];
    if (!d) return;
    e.preventDefault();
    const changes = this.items.filter((i) => this.selected.includes(i.id) && !i.locked).map((i) => {
      i.x += d[0];
      i.y += d[1];
      return { id: i.id, box: { x: i.x, y: i.y, w: i.w, h: i.h, rotation: i.rotation } };
    });
    this.layout();
    if (changes.length) this.options.onChange(changes, 'commit');
  }
}

function resize(o: Required<Box>, handle: Handle, dx: number, dy: number, keepRatio: boolean): Box {
  // Resizing works in the item's own (rotated) frame, so a rotated box grows along its sides.
  const a = (o.rotation * Math.PI) / 180;
  const lx = dx * Math.cos(a) + dy * Math.sin(a);
  const ly = -dx * Math.sin(a) + dy * Math.cos(a);
  let { w, h } = o;
  let ox = 0, oy = 0;
  if (handle.includes('e')) w = o.w + lx;
  if (handle.includes('w')) { w = o.w - lx; ox = lx; }
  if (handle.includes('s')) h = o.h + ly;
  if (handle.includes('n')) { h = o.h - ly; oy = ly; }
  const min = 1e-3;
  if (keepRatio && o.w > 0 && o.h > 0) {
    const ratio = o.w / o.h;
    if (handle === 'n' || handle === 's') w = h * ratio;
    else if (handle === 'e' || handle === 'w') h = w / ratio;
    else if (Math.abs(w / o.w) > Math.abs(h / o.h)) h = w / ratio; else w = h * ratio;
    if (handle.includes('w')) ox = o.w - w;
    if (handle.includes('n')) oy = o.h - h;
  }
  w = Math.max(min, w);
  h = Math.max(min, h);
  // Keep the opposite corner fixed: convert the local offset back to page axes.
  const gx = ox * Math.cos(a) - oy * Math.sin(a);
  const gy = ox * Math.sin(a) + oy * Math.cos(a);
  // With rotation about the centre, a size change also moves the centre; compensate so the anchor stays put.
  const dcx = (w - o.w) / 2, dcy = (h - o.h) / 2;
  const cx = dcx * Math.cos(a) - dcy * Math.sin(a), cy = dcx * Math.sin(a) + dcy * Math.cos(a);
  return { x: o.x + gx + cx - dcx, y: o.y + gy + cy - dcy, w, h, rotation: o.rotation };
}
