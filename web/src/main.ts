// The OFF42 web app: a browser shell over the off42 Rust cores (crates/off42-wasm), which run in a Web Worker
// (engine.worker.ts). Files are read from the user's disk, processed in this tab and offered back as downloads;
// nothing is sent over the network.
//
// Code layout: shell/ holds what every app shares (util.ts helpers, ui.ts controls and menus, app.ts routing, home
// screen and editor frame); apps/ holds one module per app. This file starts the engine and registers the apps.
import { viewDocument } from './apps/documents';
import { viewImage } from './apps/images';
import { setupLabelHome, viewLabel } from './apps/lbl42';
import { viewPdf } from './apps/pdf';
import { viewPresentation } from './apps/presentations';
import { viewSpreadsheet } from './apps/spreadsheets';
import { type Progress, startEngine } from './engine';
import { chooseLanguage, loadLanguage, t, translatePage } from './i18n';
import { placeIcons } from './icons';
import { type FileApp, buildFileApp, current, fileAppFor, fileApps, openFile, route, setupDrawer } from './shell/app';
import { attempt, button, setupDialog } from './shell/ui';
import { $, bytesText, message } from './shell/util';

// MARK: - Start

function setupDrop() {
  const overlay = $('drop-overlay');
  let depth = 0;
  const hasFiles = (e: DragEvent) => [...(e.dataTransfer?.types ?? [])].includes('Files');
  window.addEventListener('dragenter', (e) => {
    if (!hasFiles(e)) return;
    depth += 1;
    overlay.hidden = false;
  });
  window.addEventListener('dragleave', () => {
    depth = Math.max(0, depth - 1);
    if (!depth) overlay.hidden = true;
  });
  window.addEventListener('dragover', (e) => hasFiles(e) && e.preventDefault());
  window.addEventListener('drop', async (e) => {
    if (!hasFiles(e)) return;
    e.preventDefault();
    depth = 0;
    overlay.hidden = true;
    const dropped = e.dataTransfer?.files[0];
    if (!dropped) return;
    const app = fileApps.find((a) => a.id === current);
    await openFile({ name: dropped.name, bytes: new Uint8Array(await dropped.arrayBuffer()) }, fileAppFor(dropped.name) ?? app);
  });
}

function setupKeys() {
  document.addEventListener('keydown', (e) => {
    if (e.defaultPrevented) return;
    const target = e.target as HTMLElement;
    if (target.closest('.menu, [role="menubar"], .assistant-chat, dialog') || document.querySelector('dialog:modal')) return;
    const app = fileApps.find((a) => a.id === current);
    const open = app?.editor;
    if ((e.ctrlKey || e.metaKey) && !e.altKey && app) {
      const key = e.key.toLowerCase();
      const typing = /^(INPUT|TEXTAREA|SELECT)$/.test(target.tagName) || target.isContentEditable;
      // Undo/Redo of the editor (editing surfaces handle these keys themselves first).
      if (!typing && open?.editor?.undo && (key === 'z' || key === 'y')) {
        attempt(key === 'y' || e.shiftKey ? open.editor.redo! : open.editor.undo);
        e.preventDefault();
        return;
      }
      if (e.shiftKey) return;
      if (key === 'o') app.input.click();
      else if (key === 's' && open?.editor) attempt(open.download);
      else if (key === 'p' && open?.editor?.printable) open.ctx.print();
      else return;
      e.preventDefault();
      return;
    }
    if (e.ctrlKey || e.metaKey || /^(INPUT|TEXTAREA|SELECT)$/.test(target.tagName) || target.isContentEditable
      || target.closest('.grid-scroll')) return;
    open?.editor?.keydown?.(e);
  });
  // Changes that were not downloaded: the browser asks before the tab is closed or reloaded.
  window.addEventListener('beforeunload', (e) => {
    if (fileApps.some((app) => app.editor?.editor?.dirty?.())) e.preventDefault();
  });
}

function splashProgress({ loaded, total }: Progress, translated: boolean) {
  const value = total ? Math.min(100, Math.round((loaded / total) * 100)) : 0;
  $('splash-fill').style.width = `${value}%`;
  $('splash').setAttribute('aria-valuenow', String(value));
  if (!translated) return;
  $('splash-text').textContent = t('app.loadingPercent', { percent: value });
  $('splash-note').textContent = total ? t('app.loadingBytes', { loaded: bytesText(loaded), total: bytesText(total) }) : '';
}

async function start() {
  let translated = false;
  let last: Progress = { loaded: 0, total: 0 };
  // The engine download starts at once, in parallel with the interface catalog.
  const engine = startEngine((progress) => {
    last = progress;
    splashProgress(progress, translated);
  });
  await loadLanguage(chooseLanguage());
  translatePage();
  translated = true;
  splashProgress(last, true);

  let version: string;
  try {
    version = await engine;
  } catch (error) {
    $('splash').classList.add('failed');
    $('splash-text').textContent = t('app.engineFailed', { error: message(error) });
    $('splash-note').replaceChildren(button(t('app.reload'), () => location.reload(), { icon: 'refresh', className: 'pill-button' }));
    return;
  }
  $('engine-version').textContent = t('app.engine', { version });
  $('about-version').textContent = t('app.engine', { version });

  const apps: Pick<FileApp, 'id' | 'logo' | 'extensions' | 'formats' | 'view' | 'blank'>[] = [
    { id: 'documents', logo: 'doc', extensions: ['docx', 'odt', 'rtf', 'md', 'markdown', 'html', 'htm', 'txt'],
      formats: 'DOCX, ODT, RTF, Markdown, HTML, TXT', view: viewDocument,
      blank: { label: () => t('home.blankDocument'), menu: () => t('menu.newDocument'), untitled: () => t('documents.untitled'), ext: 'docx' } },
    { id: 'spreadsheets', logo: 'xls', extensions: ['xlsx', 'ods', 'xls', 'csv'], formats: 'XLSX, ODS, XLS, CSV', view: viewSpreadsheet,
      blank: { label: () => t('home.blankSpreadsheet'), menu: () => t('menu.newSpreadsheet'), untitled: () => t('spreadsheets.untitled'), ext: 'xlsx' } },
    { id: 'presentations', logo: 'ppt', extensions: ['pptx', 'odp'], formats: 'PPTX, ODP', view: viewPresentation,
      blank: { label: () => t('home.blankPresentation'), menu: () => t('home.blankPresentation'), untitled: () => t('presentations.untitled'), ext: 'pptx' } },
    { id: 'images', logo: 'img', extensions: ['png', 'jpg', 'jpeg', 'bmp', 'webp', 'gif'], formats: 'PNG, JPEG, BMP, WebP, GIF', view: viewImage },
    { id: 'pdf', logo: 'pdf', extensions: ['pdf'], formats: 'PDF', view: viewPdf },
    { id: 'lbl42', logo: 'labels', extensions: ['lbl42'], formats: 'LBL42', view: viewLabel,
      blank: { label: () => t('lbl.blankLabel'), menu: () => t('lbl.newLabel'), untitled: () => t('lbl.untitled'), ext: 'lbl42' } },
  ];
  for (const spec of apps) {
    const app = spec as FileApp;
    fileApps.push(app);
    buildFileApp(app);
  }
  // LBL42's home shows the gallery of finished labels under the open strip.
  setupLabelHome(fileApps.find((a) => a.id === 'lbl42')!);
  placeIcons();
  setupDrawer();
  ['about', 'stats', 'confirm'].forEach((id) => setupDialog($<HTMLDialogElement>(id)));
  setupDrop();
  setupKeys();
  window.addEventListener('popstate', route);
  route();
  document.getElementById('tool-entry')?.remove();
  $('app').hidden = false;
  $('splash').classList.add('done');
  setTimeout(() => $('splash').remove(), 400);
  document.body.dataset.ready = 'true';
}

start();
