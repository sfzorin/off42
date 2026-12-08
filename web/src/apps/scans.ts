import { el } from '../dom';
import { surfaceAssistant } from '../assistant';
import { call, json } from '../engine';
import { t } from '../i18n';
import { appLogo } from '../icons';
import { topBar } from '../shell/app';
import { button, notify } from '../shell/ui';
import { $, MIME, download, message } from '../shell/util';
import { Renderer } from './pdf';

type ScanPage = { title: string; pdf: Uint8Array; index: number; preview?: string };

async function readPages(file: File): Promise<ScanPage[]> {
  if (file.type === 'application/pdf' || /\.pdf$/i.test(file.name)) {
    const pdf = new Uint8Array(await file.arrayBuffer());
    const { handle } = await json<{handle?: number}>('pdfOpen', pdf, '');
    if (!handle) throw new Error(t('pdf.encrypted'));
    try {
      const state = await json<{pages: unknown[]}>('pdfState', handle);
      return state.pages.map((_, index) => ({ title: `${file.name} · ${t('pdf.page')} ${index + 1}`, pdf, index }));
    } finally { await call('pdfClose', handle); }
  }
  const image = await createImageBitmap(file);
  const canvas = document.createElement('canvas');
  // Keep phone photos within a practical canvas size while preserving their aspect ratio and EXIF orientation.
  const scale = Math.min(1, 4096 / Math.max(image.width, image.height));
  canvas.width = Math.max(1, Math.round(image.width * scale));
  canvas.height = Math.max(1, Math.round(image.height * scale));
  try {
    const context = canvas.getContext('2d')!;
    context.fillStyle = '#fff';
    context.fillRect(0, 0, canvas.width, canvas.height);
    context.drawImage(image, 0, 0, canvas.width, canvas.height);
  } finally { image.close(); }
  const blob = await new Promise<Blob>((resolve, reject) => canvas.toBlob(b => b ? resolve(b) : reject(new Error(file.name)), 'image/jpeg', 0.94));
  const jpeg = new Uint8Array(await blob.arrayBuffer());
  const page = { width: canvas.width, height: canvas.height, length: jpeg.length };
  const pdf = await call<Uint8Array>('deckImagesPdf', page.width * 0.75, page.height * 0.75, jpeg, JSON.stringify([page]));
  return [{ title: file.name, pdf, index: 0, preview: URL.createObjectURL(blob) }];
}

export function buildScans() {
  const pages: ScanPage[] = [];
  const list = el('ol', { className: 'scan-pages', aria: { label: t('pdf.pages') } });
  const files = el('input', { type: 'file', multiple: true, accept: 'image/*,application/pdf', hidden: true });
  const camera = el('input', { type: 'file', accept: 'image/*', capture: 'environment', hidden: true });
  let pending = false;
  let dirty = false;
  let revision = 0;
  const add = button(t('scans.add'), () => files.click());
  const photo = button(t('scans.photo'), () => camera.click());
  photo.hidden = !matchMedia('(pointer: coarse)').matches;
  const save = button(t('scans.save'), async () => {
    await withControls(async () => {
      const renderer = new Renderer();
      try {
        const { bytes } = await renderer.request<{ bytes: Uint8Array }>('assemblePages', { pages: pages.map(({ pdf, index }) => ({ pdf, index })) });
        download(bytes, 'Scan.pdf', MIME.pdf);
        dirty = false;
      } finally { renderer.dispose(); }
    });
  }, { className: 'pill-button', icon: 'download' });
  const section = el('section', { id: 'scans', hidden: true, className: 'screen' }, topBar(),
    el('div', { className: 'scan-workspace' }, el('h1', {}, appLogo('scan', 36), 'SCN42'),
      el('p', { className: 'muted', textContent: t('landing.scans') }),
      el('div', { className: 'actions' }, add, photo, save), files, camera, list));
  function movePage(from: number, to: number) {
    if (from === to) return;
    const [page] = pages.splice(from, 1);
    pages.splice(to, 0, page);
    revision++;
    dirty = true;
    render();
  }
  const scanState = () => ({ pageCount: pages.length, revision, busy: pending });
  const assistant = surfaceAssistant({
    kind: 'scan',
    snapshot: scanState,
    actions: () => [
      { id: 'get_scan_info', label: t('pdf.pages'), readOnly: true, run: scanState },
      { id: 'move_page', label: t('pdf.movePage'), disabled: pending || pages.length < 2,
        value: 'from,to,revision (1-based current page, final position, revision from get_scan_info)',
        run(value) {
          const match = /^\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)\s*$/.exec(value ?? '');
          if (!match) throw new Error('Use from,to,revision.');
          const [from, to, expectedRevision] = match.slice(1).map(Number);
          if (pending || expectedRevision !== revision) throw new Error(t('ai.stale'));
          if (from < 1 || from > pages.length || to < 1 || to > pages.length) throw new Error('Page number is outside this scan.');
          movePage(from - 1, to - 1);
        } },
    ],
  });
  section.append(assistant.element);
  function render() {
    add.disabled = photo.disabled = pending;
    save.disabled = pending || pages.length === 0;
    list.replaceChildren(...pages.map((page, i) => {
      const up = button('↑', () => movePage(i, i - 1), { title: t('pdf.moveUp') });
      const down = button('↓', () => movePage(i, i + 1), { title: t('pdf.moveDown') });
      const remove = button('×', () => {
        pages.splice(i, 1);
        revision++;
        if (page.preview) URL.revokeObjectURL(page.preview);
        dirty = pages.length > 0;
        render();
      }, { title: t('pdf.deletePage') });
      up.disabled = pending || i === 0;
      down.disabled = pending || i + 1 === pages.length;
      remove.disabled = pending;
      return el('li', {}, page.preview && el('img', { src: page.preview, alt: '' }), el('span', { textContent: `${i + 1}. ${page.title}` }), up, down, remove);
    }));
  }
  // Files added (or dropped) while an import or save runs wait here and are imported after it.
  const queued: File[] = [];
  async function withControls(action: () => Promise<void>) {
    if (pending) return;
    pending = true;
    render();
    try { await action(); } catch (error) { notify(message(error), 'warn'); }
    finally {
      pending = false;
      render();
      if (queued.length) void append([]);
    }
  }
  function append(selected: File[]) {
    queued.push(...selected);
    if (pending) return Promise.resolve();
    return withControls(async () => {
      for (let file = queued.shift(); file; file = queued.shift()) {
        // One unreadable file is reported; the others are still imported.
        try {
          const imported = await readPages(file);
          for (const page of imported) pages.push(page);
          if (imported.length) { dirty = true; revision++; }
        } catch (error) { notify(`${file.name}: ${message(error)}`, 'warn'); }
      }
    });
  }
  for (const input of [files, camera]) input.addEventListener('change', () => {
    const selected = Array.from(input.files ?? []);
    input.value = '';
    void append(selected);
  });
  window.addEventListener('beforeunload', e => { if (dirty || pending) e.preventDefault(); });
  $('app').append(section);
  render();
  return append;
}
