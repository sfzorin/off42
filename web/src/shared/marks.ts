// Signatures and stamps for every app (the macOS signature and stamp library, in the browser). `chooseMark()` opens
// one dialog: the user's library, a handwritten-signature generator and the stamp templates. The library keeps each
// mark as a recipe (IndexedDB, this browser only), so every insertion renders a fresh impression, as on the Mac.
// Apps place the returned PNG themselves (PDF image stamp, picture in a document, layer on an image).
import { el } from '../dom';
import { call, json } from '../engine';
import { language, t } from '../i18n';
import { icon } from '../icons';
import { segmented } from '../shell/kit';
import { button, errorNote, showAttached } from '../shell/ui';
import { MIME, debounce, imageFrom, message, seed, today } from '../shell/util';

export type SignatureRecipe = { kind: 'signature'; name: string; design: string; pen: number; ink: string };
export type StampRecipe = { kind: 'stamp'; template: string; values: Record<string, string>; ink: string };
export type MarkRecipe = SignatureRecipe | StampRecipe;
export type LibraryMark = { id: string; title: string; recipe: MarkRecipe; created: number };
/** A rendered mark: PNG bytes, pixel size and a suggested printed size in millimetres. */
export type Mark = { png: Uint8Array; width: number; height: number; widthMm: number; heightMm: number; recipe: MarkRecipe; title: string };

type Option = { value: number | string; title: string };
type Field = { key: string; label: string; example: string; multiline: boolean; date: boolean };
export type StampTemplate = { id: string; title: string; category: string; round: boolean; ink: string; fields: Field[] };

// MARK: - Rendering

/** Pixel height of a signature at insertion (about 300 dpi for a 20 mm tall signature). */
const SIGNATURE_PX = 240;
const STAMP_SCALE = 2;

/** Renders a mark with a new impression (tilt, pressure, ink grain) each time. */
export async function renderMark(recipe: MarkRecipe, title = ''): Promise<Mark> {
  const png = recipe.kind === 'signature'
    ? await call<Uint8Array>('signaturePng', recipe.name, recipe.design, seed(), recipe.ink, recipe.pen, SIGNATURE_PX)
    : await call<Uint8Array>('stampPng', recipe.template, JSON.stringify(recipe.values), recipe.ink, seed(), STAMP_SCALE);
  const { width, height } = pngSize(png);
  // Signatures print about 20 mm tall; stamps keep the engine's own scale (STAMP_SCALE pixels per point × 72 / 25.4).
  const mm = recipe.kind === 'signature' ? { h: 20, w: (20 * width) / height }
    : { w: (width / STAMP_SCALE) * (25.4 / 72), h: (height / STAMP_SCALE) * (25.4 / 72) };
  return { png, width, height, widthMm: mm.w, heightMm: mm.h, recipe, title };
}

function pngSize(png: Uint8Array) {
  const view = new DataView(png.buffer, png.byteOffset, png.byteLength);
  return { width: view.getUint32(16), height: view.getUint32(20) };
}

// MARK: - Library (IndexedDB)

const DB = 'off42-marks';
const STORE = 'marks';

function database(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const request = indexedDB.open(DB, 1);
    request.onupgradeneeded = () => request.result.createObjectStore(STORE, { keyPath: 'id' });
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}

async function transact<T>(mode: IDBTransactionMode, run: (store: IDBObjectStore) => IDBRequest<T>): Promise<T> {
  const db = await database();
  return new Promise<T>((resolve, reject) => {
    const tx = db.transaction(STORE, mode);
    const request = run(tx.objectStore(STORE));
    tx.oncomplete = () => { db.close(); resolve(request.result); };
    tx.onerror = () => { db.close(); reject(tx.error); };
  });
}

/** The saved marks, newest first; empty when storage is unavailable (private windows). */
export async function libraryMarks(): Promise<LibraryMark[]> {
  try {
    const all = await transact<LibraryMark[]>('readonly', (s) => s.getAll() as IDBRequest<LibraryMark[]>);
    return all.sort((a, b) => b.created - a.created);
  } catch {
    return [];
  }
}

export async function saveMark(title: string, recipe: MarkRecipe): Promise<LibraryMark | null> {
  const item: LibraryMark = { id: `${Date.now().toString(36)}-${seed()}`, title, recipe, created: Date.now() };
  try {
    await transact('readwrite', (s) => s.put(item));
    return item;
  } catch {
    return null;
  }
}

export async function deleteMark(id: string): Promise<void> {
  try { await transact('readwrite', (s) => s.delete(id)); } catch { /* nothing stored */ }
}

// MARK: - Dialog

let cachedOptions: Promise<{ forms: Option[]; pens: Option[]; inks: Option[] }> | null = null;
let cachedTemplates: Promise<StampTemplate[]> | null = null;
const signatureOptions = () => (cachedOptions ??= json('signatureOptions'));
const stampTemplates = () => (cachedTemplates ??= json<StampTemplate[]>('stampTemplates', language));

/** Opens the signature and stamp dialog; resolves with the mark to place, or null when cancelled. */
export function chooseMark(options: { start?: 'library' | 'signature' | 'stamp' } = {}): Promise<Mark | null> {
  return new Promise((resolve) => {
    const dialog = el('dialog', { className: 'marks-dialog', aria: { label: t('marks.title') } });
    let result: Mark | null = null;
    const finish = (mark: Mark | null) => { result = mark; dialog.close(); };
    dialog.addEventListener('close', () => { dialog.remove(); resolve(result); });

    const panes = { library: el('div', { className: 'marks-pane' }), signature: el('div', { className: 'marks-pane' }), stamp: el('div', { className: 'marks-pane' }) };
    const insert = el('button', { type: 'button', className: 'pill-button', disabled: true }, icon('check'), el('span', { textContent: t('marks.insert') }));
    const keep = el('input', { type: 'checkbox', checked: true });
    const keepLabel = el('label', { className: 'check marks-keep' }, keep, el('span', { textContent: t('marks.keep') }));
    let pending: (() => Promise<Mark>) | null = null;
    let pendingRecipe: { title: string; recipe: MarkRecipe } | null = null;
    const ready = (render: (() => Promise<Mark>) | null, save: { title: string; recipe: MarkRecipe } | null) => {
      pending = render;
      pendingRecipe = save;
      insert.disabled = !render;
      keepLabel.hidden = !save;
    };
    insert.addEventListener('click', async () => {
      if (!pending) return;
      insert.disabled = true;
      try {
        if (keep.checked && pendingRecipe) await saveMark(pendingRecipe.title, pendingRecipe.recipe);
        finish(await pending());
      } catch (error) {
        insert.disabled = false;
        foot.prepend(errorNote(message(error)));
      }
    });
    const tabs = segmented({ value: options.start ?? 'library', label: t('marks.title'), items: [
      { value: 'library', label: t('marks.library') }, { value: 'signature', label: t('sig.title') }, { value: 'stamp', label: t('stamp.title') },
    ], onChange: (v) => show(v) });
    const show = (pane: keyof typeof panes) => {
      for (const [k, p] of Object.entries(panes)) p.hidden = k !== pane;
      ready(null, null);
      if (pane === 'library') fillLibrary();
      if (pane === 'signature' && !panes.signature.childElementCount) buildSignature();
      if (pane === 'stamp' && !panes.stamp.childElementCount) buildStamp();
    };
    const foot = el('footer', { className: 'marks-foot' }, keepLabel,
      button(t('common.cancel'), () => finish(null), { className: 'text-button' }), insert);
    dialog.append(
      el('header', { className: 'marks-head' }, el('h2', { textContent: t('marks.title') }), tabs,
        button('', () => finish(null), { icon: 'close', title: t('files.close'), className: 'icon-button' })),
      el('div', { className: 'marks-body' }, panes.library, panes.signature, panes.stamp), foot);
    document.body.append(dialog);
    showAttached(dialog);

    // Library: each saved mark as a tile; a click selects it, a double click inserts it.
    const fillLibrary = async () => {
      const items = await libraryMarks();
      if (!items.length) {
        panes.library.replaceChildren(el('div', { className: 'marks-empty' }, icon('signatures', 'icon big'),
          el('p', { textContent: t('marks.empty') }),
          el('div', { className: 'actions center' },
            button(t('marks.newSignature'), () => { tabs.set('signature'); show('signature'); }, { className: 'outline-button' }),
            button(t('marks.newStamp'), () => { tabs.set('stamp'); show('stamp'); }, { className: 'outline-button' }))));
        return;
      }
      const grid = el('div', { className: 'marks-grid', role: 'listbox', aria: { label: t('marks.library') } });
      for (const item of items) {
        const frame = el('div', { className: 'marks-paper' }, el('span', { className: 'spinner' }));
        const remove = button('', async () => { await deleteMark(item.id); fillLibrary(); },
          { icon: 'close', title: t('marks.delete'), className: 'icon-button marks-delete' });
        const tile = el('div', { className: 'marks-tile', role: 'option', tabIndex: 0, aria: { selected: 'false', label: item.title } },
          frame, el('span', { className: 'marks-title', textContent: item.title }), remove);
        const pick = () => {
          grid.querySelectorAll('.marks-tile').forEach((x) => x.setAttribute('aria-selected', String(x === tile)));
          ready(() => renderMark(item.recipe, item.title), null);
        };
        tile.addEventListener('click', (e) => { if (!(e.target as HTMLElement).closest('.marks-delete')) pick(); });
        tile.addEventListener('dblclick', () => { pick(); insert.click(); });
        tile.addEventListener('keydown', (e) => { if (e.key === 'Enter') { pick(); insert.click(); } });
        grid.append(tile);
        renderMark(item.recipe).then((m) => frame.replaceChildren(imageFrom(m.png, MIME.png, item.title)))
          .catch((error) => frame.replaceChildren(errorNote(message(error))));
      }
      panes.library.replaceChildren(grid);
    };

    // Signature generator: name, form, pen and ink; six designs to choose from.
    const buildSignature = async () => {
      const opts = await signatureOptions();
      const name = el('input', { value: '', placeholder: t('marks.namePlaceholder'), autocomplete: 'name' });
      const form = el('select', {}, ...opts.forms.map((o) => el('option', { value: String(o.value), textContent: t(`sig.form.${o.value}`) })));
      let pen = Number(opts.pens[0].value);
      let ink = 'blue';
      const pens = segmented({ value: String(pen), label: t('sig.pen'), items: opts.pens.map((o) => ({ value: String(o.value), label: t(`sig.pen.${o.value}`) })),
        onChange: (v) => { pen = Number(v); redraw(); } });
      const inks = segmented({ value: ink, label: t('sig.ink'), items: opts.inks.map((o) => ({ value: String(o.value), label: t(`ink.${o.value}`) })),
        onChange: (v) => { ink = v; redraw(); } });
      inks.classList.add('marks-inks');
      inks.querySelectorAll('button').forEach((b, i) => b.replaceChildren(el('span', { className: `ink-dot ink-${opts.inks[i].value}` })));
      const grid = el('div', { className: 'marks-grid', role: 'listbox', aria: { label: t('sig.title') } });
      let designs: string[] = [];
      let generation = 0;
      let chosen = -1;
      const recipe = (i: number): SignatureRecipe => ({ kind: 'signature', name: name.value.trim(), design: designs[i], pen, ink });
      const redraw = async () => {
        const mine = ++generation;
        const text = name.value.trim();
        if (!text) {
          grid.replaceChildren(el('p', { className: 'marks-hint', textContent: t('marks.typeName') }));
          ready(null, null);
          return;
        }
        grid.replaceChildren(...designs.map((_, i) => {
          const frame = el('div', { className: 'marks-paper signature' }, el('span', { className: 'spinner' }));
          const tile = el('div', { className: 'marks-tile', role: 'option', tabIndex: 0, aria: { selected: String(i === chosen), label: t('sig.variant', { number: i + 1 }) } }, frame);
          const pick = () => {
            chosen = i;
            grid.querySelectorAll('.marks-tile').forEach((x) => x.setAttribute('aria-selected', String(x === tile)));
            ready(() => renderMark(recipe(i), text), { title: text, recipe: recipe(i) });
          };
          tile.addEventListener('click', pick);
          tile.addEventListener('dblclick', () => { pick(); insert.click(); });
          tile.addEventListener('keydown', (e) => { if (e.key === 'Enter') { pick(); insert.click(); } });
          renderMark(recipe(i)).then((m) => { if (mine === generation) frame.replaceChildren(imageFrom(m.png, MIME.png, t('sig.alt', { name: text }))); })
            .catch((error) => { if (mine === generation) frame.replaceChildren(errorNote(message(error))); });
          return tile;
        }));
        if (chosen >= 0) ready(() => renderMark(recipe(chosen), text), { title: text, recipe: recipe(chosen) });
      };
      const generate = async () => {
        designs = await json<string[]>('signatureDesigns', 6, Number(form.value), seed());
        chosen = -1;
        ready(null, null);
        await redraw();
      };
      form.addEventListener('change', generate);
      name.addEventListener('input', debounce(redraw, 250));
      panes.signature.replaceChildren(
        el('div', { className: 'marks-settings' },
          el('label', { className: 'field' }, el('span', { className: 'field-label', textContent: t('sig.name') }), name),
          el('label', { className: 'field' }, el('span', { className: 'field-label', textContent: t('sig.form') }), form),
          el('div', { className: 'field' }, el('span', { className: 'field-label', textContent: t('sig.pen') }), pens),
          el('div', { className: 'field' }, el('span', { className: 'field-label', textContent: t('sig.ink') }), inks),
          button(t('sig.newVariants'), generate, { icon: 'refresh', className: 'outline-button' })),
        grid);
      await generate();
      name.focus();
    };

    // Stamp: template, its fields and ink; the preview shows the impression that will be inserted.
    const buildStamp = async () => {
      const [templates, opts] = await Promise.all([stampTemplates(), signatureOptions()]);
      const select = el('select');
      const groups = new Map<string, HTMLOptGroupElement>();
      for (const tpl of templates) {
        if (!groups.has(tpl.category)) groups.set(tpl.category, el('optgroup', { label: tpl.category }));
        groups.get(tpl.category)!.append(el('option', { value: tpl.id, textContent: tpl.title }));
      }
      select.append(...groups.values());
      const preferred = ({ en: 'us.corporate', ru: 'ru.ooo', tr: 'tr.kase', de: 'de.firm', fr: 'fr.tampon', it: 'it.timbro',
        es: 'es.sello', pt: 'pt.carimbo', pl: 'pl.pieczatka', hu: 'eu.round' } as Record<string, string>)[language] ?? 'office.approved';
      if (templates.some((x) => x.id === preferred)) select.value = preferred;
      const inkSelect = el('select', {}, el('option', { value: '', textContent: t('stamp.defaultInk') }),
        ...opts.inks.map((o) => el('option', { value: String(o.value), textContent: t(`ink.${o.value}`) })));
      const fields = el('div', { className: 'fields-stack' });
      const preview = el('div', { className: 'marks-paper stamp checker', aria: { live: 'polite' } });
      const inputs = new Map<string, HTMLInputElement | HTMLTextAreaElement>();
      const current = () => templates.find((x) => x.id === select.value)!;
      const recipe = (): StampRecipe => ({ kind: 'stamp', template: select.value, ink: inkSelect.value,
        values: Object.fromEntries([...inputs].map(([k, input]) => [k, input.value])) });
      let generation = 0;
      const draw = async () => {
        const mine = ++generation;
        const r = recipe();
        ready(() => renderMark(r, current().title), { title: current().title, recipe: r });
        try {
          const m = await renderMark(r);
          if (mine === generation) preview.replaceChildren(imageFrom(m.png, MIME.png, current().title));
        } catch (error) {
          if (mine === generation) { preview.replaceChildren(errorNote(message(error))); ready(null, null); }
        }
      };
      const live = debounce(draw, 200);
      const showFields = () => {
        inputs.clear();
        fields.replaceChildren(...current().fields.map((f) => {
          const input = f.multiline ? el('textarea', { rows: 3 }) : el('input');
          input.value = f.date ? today() : f.example;
          input.addEventListener('input', live);
          inputs.set(f.key, input);
          return el('label', { className: 'field' }, el('span', { className: 'field-label', textContent: f.label }), input);
        }));
      };
      select.addEventListener('change', () => { showFields(); draw(); });
      inkSelect.addEventListener('change', draw);
      showFields();
      panes.stamp.replaceChildren(
        el('div', { className: 'marks-settings' },
          el('label', { className: 'field' }, el('span', { className: 'field-label', textContent: t('stamp.template') }), select),
          fields,
          el('label', { className: 'field' }, el('span', { className: 'field-label', textContent: t('sig.ink') }), inkSelect),
          el('p', { className: 'note', textContent: t('stamp.fonts') })),
        el('div', { className: 'marks-stamp-stage' }, preview, button(t('common.newImpression'), draw, { icon: 'refresh', className: 'outline-button' })));
      await draw();
    };

    // Start where asked; an empty library opens the signature generator instead.
    libraryMarks().then((items) => {
      const start = options.start ?? (items.length ? 'library' : 'signature');
      tabs.set(start);
      show(start);
    });
  });
}
