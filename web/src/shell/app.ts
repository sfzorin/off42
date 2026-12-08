// The app shell: app list, drawer, routing, top bar, recent files, the file-app home screen and editor frame,
// printing, zoom, edit sessions and history controls.
import { type EditorAction, fileAssistant, surfaceAssistant } from '../assistant';
import { type Selection as AssistantSelection } from '../assistant-context';
import { el } from '../dom';
import { searchCommands } from './command-search';
import { call, json } from '../engine';
import { LANGUAGES, language, switchLanguage, t } from '../i18n';
import { appLogo, icon } from '../icons';
import products from '../products.json';
import { type MenuItem, type MenuSpec, SEP, ask, attempt, busy, button, closeMenus, dropdown, menubar, notify, setupDialog, showAbout, tool } from './ui';import { $, MAC, MIME, bytesText, download, extension, message, percent, rtl, shortcut, stem } from './util';

// MARK: - Apps, drawer and routing

export type AppId = keyof typeof products;
export const APPS: { id: AppId; logo: string; name: () => string }[] = [
  { id: 'documents', logo: 'doc', name: () => t('nav.documents') },
  { id: 'spreadsheets', logo: 'xls', name: () => t('nav.spreadsheets') },
  { id: 'presentations', logo: 'ppt', name: () => t('nav.presentations') },
  { id: 'images', logo: 'img', name: () => t('nav.images') },
  { id: 'pdf', logo: 'pdf', name: () => 'PDF' },
  { id: 'scans', logo: 'scan', name: () => t('nav.scans') },
  { id: 'lbl42', logo: 'labels', name: () => t('nav.labels') },
];
export const appInfo = (id: AppId) => APPS.find((a) => a.id === id)!;
export const toolSetup: Partial<Record<AppId, () => void>> = {
};
/** Former tool ids that now open another app (old links and bookmarks). Signatures and stamps live in PDF ▸ Sign. */
export const APP_ALIASES: Record<string, AppId> = { labels: 'lbl42', signatures: 'pdf' };
export const initialised = new Set<string>();
export let current: AppId = 'documents';

export function route() {
  const root = location.pathname === '/app/' || location.pathname === '/';
  // Early releases bookmarked tools as /app/#signatures and /app/#documents.
  const segment = root ? location.hash.slice(1) : location.pathname.split('/')[3];
  const requested = (APP_ALIASES[segment] ?? segment) as AppId;
  const id = APPS.some((a) => a.id === requested) ? requested : 'documents';
  current = id;
  closeMenus(0);
  document.querySelectorAll<HTMLElement>('#app > .screen').forEach((s) => (s.hidden = s.id !== id));
  document.querySelectorAll<HTMLElement>('.drawer-app').forEach((a) => {
    if (a.dataset.app === id) a.setAttribute('aria-current', 'page');
    else a.removeAttribute('aria-current');
  });
  const path = toolPath(id);
  if (root || segment in APP_ALIASES) history.replaceState(null, '', path);
  document.title = appInfo(id).name() + ' – OFF42';
  const product = products[id].toLowerCase();
  for (const [rel, href] of [['manifest', path + 'manifest.webmanifest'], ['apple-touch-icon', `/app/app-icons/${product}-192.png`]]) {
    const link = document.querySelector<HTMLLinkElement>(`link[rel="${rel}"]`) ?? el('link', { rel });
    link.href = href;
    if (!link.isConnected) document.head.append(link);
  }
  document.querySelector('meta[name="description"]')?.setAttribute('content', t('landing.' + id));
  document.querySelector('link[rel="canonical"]')?.setAttribute('href', location.origin + path);
  document.querySelectorAll<HTMLLinkElement>('link[hreflang]').forEach(link => {
    link.href = toolPath(id, link.hreflang === 'x-default' ? 'en' : link.hreflang);
  });
  if (!initialised.has(id) && toolSetup[id]) {
    initialised.add(id);
    toolSetup[id]!();
  }
}

export function toolPath(id: AppId, lang = language) { return '/app/' + lang + '/' + id + '/'; }

export function navigate(id: AppId) {
  const path = toolPath(id);
  if (location.pathname === path && current === id) return closeMenus(0);
  if (location.pathname !== path) history.pushState(null, '', path);
  route();
}

export function setupDrawer() {
  const drawer = $<HTMLDialogElement>('drawer');
  $('drawer-apps').replaceChildren(...APPS.map((app) => {
    const link = el('a', { className: 'drawer-app', href: toolPath(app.id), dataset: { app: app.id } }, appLogo(app.logo, 22),
      el('span', { textContent: app.name() }));
    link.addEventListener('click', (event) => {
      if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey || event.button !== 0) return;
      if (matchMedia('(display-mode: standalone)').matches && current !== app.id) return;
      event.preventDefault();
      drawer.close();
      navigate(app.id);
    });
    return link;
  }));
  const site = `/${language}/`;
  $<HTMLAnchorElement>('drawer-download').href = `${site}download/`;
  $<HTMLAnchorElement>('drawer-about').href = `${site}about/`;
  $<HTMLAnchorElement>('drawer-privacy').href = `${site}privacy/`;
  $<HTMLAnchorElement>('about-site').href = site;
  $<HTMLAnchorElement>('about-privacy-link').href = `${site}privacy/`;
  $<HTMLAnchorElement>('about-download').href = `${site}download/`;
  setupDialog(drawer);
  // Keep Tab inside the drawer while it is open.
  drawer.addEventListener('keydown', (e) => {
    if (e.key !== 'Tab') return;
    const focusable = [...drawer.querySelectorAll<HTMLElement>('a[href], button')].filter((n) => n.offsetParent);
    const first = focusable[0];
    const last = focusable.at(-1)!;
    if (e.shiftKey && document.activeElement === first) {
      last.focus();
      e.preventDefault();
    } else if (!e.shiftKey && document.activeElement === last) {
      first.focus();
      e.preventDefault();
    }
  });
}

export function openDrawer() {
  closeMenus(0);
  const drawer = $<HTMLDialogElement>('drawer');
  drawer.showModal();
  (drawer.querySelector<HTMLElement>('.drawer-app[aria-current]') ?? drawer.querySelector<HTMLElement>('.drawer-app'))?.focus();
}

export function languageItems(): MenuItem[] {
  return LANGUAGES.map(([code, name]) => ({ label: name, lang: code, checked: code === language, radio: true,
    run: () => switchLanguage(code) }));
}

/** The top bar of a home screen: ☰ (the drawer, to switch apps), the wordmark and Help. The app's name, its actions
 * and the language picker live in the start screen's left column. */
export function topBar(): HTMLElement {
  const menuButton = el('button', { type: 'button', className: 'icon-button menu-button', title: t('bar.menu'),
    aria: { label: t('bar.menu') } }, icon('menu'));
  menuButton.addEventListener('click', openDrawer);
  const helpButton = el('button', { type: 'button', className: 'icon-button help-button', title: t('bar.help'),
    aria: { label: t('bar.help') } }, icon('help'));
  helpButton.addEventListener('click', showAbout);
  const wordmark = el('a', { className: 'wordmark small', href: `/${language}/`, dir: 'ltr', aria: { label: 'OFF42' } });
  wordmark.innerHTML = 'off<span class="wm-n">42<svg class="wm-star" viewBox="0 0 24 24" aria-hidden="true"><path d="M12 2v20M2 12h20M4.9 4.9l14.2 14.2M19.1 4.9 4.9 19.1"/></svg></span>';
  return el('header', { className: 'topbar' }, menuButton, wordmark, el('span', { className: 'topbar-space' }),
    el('div', { className: 'topbar-end' }, helpButton));
}

// MARK: - Recent files
//
// Only names, sizes and times are stored (localStorage, this browser only). The bytes of files opened in this tab
// stay in memory, so those reopen at once; older entries ask for the file again.

export type Recent = { app: AppId; name: string; size: number; at: number };
export const RECENT_KEY = 'off42.recent';
export const sessionFiles = new Map<string, Uint8Array>();
export const recentKey = (r: { app: string; name: string; size: number }) => `${r.app}\u0000${r.name}\u0000${r.size}`;

export function loadRecent(): Recent[] {
  try {
    const list = JSON.parse(localStorage.getItem(RECENT_KEY) ?? '[]');
    return Array.isArray(list) ? list.filter((r) => r && typeof r.name === 'string' && typeof r.app === 'string'
      && Number.isFinite(r.size) && Number.isFinite(r.at)) : [];
  } catch {
    return [];
  }
}

export function saveRecent(list: Recent[]) {
  try {
    localStorage.setItem(RECENT_KEY, JSON.stringify(list.slice(0, 40)));
  } catch {
    // Storage may be unavailable (private mode, blocked site data): the list then lasts for this tab only.
  }
}

export let memoryRecent: Recent[] | null = null;
export const recentList = () => memoryRecent ?? loadRecent();

export function remember(app: AppId, file: OpenFile) {
  const entry: Recent = { app, name: file.name, size: file.bytes.length, at: Date.now() };
  const list = [entry, ...recentList().filter((r) => recentKey(r) !== recentKey(entry))];
  saveRecent(list);
  if (loadRecent().length === 0) memoryRecent = list;
  sessionFiles.delete(recentKey(entry));
  sessionFiles.set(recentKey(entry), file.bytes);
  while (sessionFiles.size > 12) sessionFiles.delete(sessionFiles.keys().next().value!);
}

export function forget(entry: Recent) {
  const list = recentList().filter((r) => recentKey(r) !== recentKey(entry));
  saveRecent(list);
  if (memoryRecent) memoryRecent = list;
  sessionFiles.delete(recentKey(entry));
}

export function whenText(at: number): string {
  const date = new Date(at);
  const now = new Date();
  const midnight = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  const days = Math.round((midnight(now) - midnight(date)) / 86_400_000);
  if (days === 0 || days === 1) {
    const day = new Intl.RelativeTimeFormat(language, { numeric: 'auto' }).format(-days, 'day');
    const time = new Intl.DateTimeFormat(language, { hour: 'numeric', minute: '2-digit' }).format(date);
    return t('home.when', { day: day.charAt(0).toLocaleUpperCase(language) + day.slice(1), time });
  }
  return new Intl.DateTimeFormat(language, { day: 'numeric', month: 'short',
    year: date.getFullYear() === now.getFullYear() ? undefined : 'numeric' }).format(date);
}

// MARK: - File apps: home screen and editor

/** A file to show; `blank` is a new file (File ▸ New, the start screen's New cards), `theme` the slide theme it starts in. */
export type OpenFile = { name: string; bytes: Uint8Array; blank?: boolean; theme?: string };
export type Context = {
  file: OpenFile; kind: string;
  assistantActions: () => EditorAction[];
  /** The file name without extension as currently shown in the title row (Rename changes it). */
  stem: () => string;
  save: (data: Uint8Array | string, ext: string) => void;
  print: () => void;
  /** Editors that edit report their state: shown as "Edited"/"Saved" next to the file name; menus are rebuilt. */
  changed: () => void;
  showSidebar: (shown: boolean) => void;
};
export type Editor = {
  body: HTMLElement;
  assistant?: HTMLElement;
  assistantActions?: () => EditorAction[];
  assistantState?: () => unknown;
  toolbar: (HTMLElement | 'sep')[];
  /** Download as ▸ entries (editors without `saveAs`). */
  exports: { label: string; ext: string; run: () => Promise<void> }[];
  /** File ▸ Save As… in place of Download as ▸ (DOC42): saving in another format converts the open file. */
  saveAs?: SaveAs;
  /** ⌘/Ctrl shortcuts of the editor beyond the shell's own (DOC42: ⌘1 Pages, ⌘2 Text); true when handled. */
  shortcut?: (e: KeyboardEvent) => boolean;
  extraExports?: { label: string; run: () => Promise<void> }[];
  fileItems?: MenuItem[];
  menus?: MenuSpec[];
  actions?: HTMLElement[];
  badge?: { text: string; title: string };
  printable?: (current: () => boolean) => Node | Promise<Node | undefined>;
  keydown?: (e: KeyboardEvent) => void;
  dispose?: () => void;
  /** Download in the file's own format (the edited content); without it Download returns the file as opened. */
  download?: () => Promise<void>;
  /** Changes since the file was opened, created or last downloaded. */
  dirty?: () => boolean;
  pendingEdits?: () => boolean;
  settle?: () => Promise<void>;
  /** Whether anything was edited in this editor (shows the Edited/Saved state). */
  edited?: () => boolean;
  undo?: () => unknown;
  redo?: () => unknown;
  /** Left panel: page or slide thumbnails, outline (kit `thumbRail`). The shell adds its show/hide toggle. */
  sidebar?: HTMLElement;
  /** Right panel: the inspector for the selection (kit `section`/`row`). The shell adds its show/hide toggle. */
  inspector?: HTMLElement;
};
/**
 * A format Save As offers; `loss` is the line shown before saving when the file has formatting the format drops.
 * A `copy` format (PDF) cannot be edited: it is downloaded alongside and the editor stays on the open file, unsaved
 * changes included; its line names that file.
 */
export type SaveFormat = { ext: string; label: string; loss?: string; copy?: boolean };
export type SaveAs = {
  /** The formats the editor writes; `current` (the open file's format) is the default choice. */
  formats: SaveFormat[];
  current: string;
  /** The file's content in another format (not downloaded yet), or null when the person cancelled a question. */
  write: (ext: string) => Promise<Uint8Array | null>;
  /** Set when the open file's own format cannot be written (Word 97 .doc): Download opens Save As in `current`
   *  instead, and the dialog shows this line. */
  note?: string;
};

export type FileApp = {
  id: AppId; logo: string; extensions: string[]; formats: string;
  view: (ctx: Context) => Promise<Editor>;
  section: HTMLElement; home: HTMLElement; editorHost: HTMLElement; input: HTMLInputElement; search: HTMLInputElement;
  renderRecent: () => void;
  /** Shows the start screen again: its tab follows the recent files (Recent when there are some, else New). */
  showHome: () => void;
  /** The start screen's New tab (the blank card); apps with templates (LBL42) fill it with their chooser. */
  newPane?: HTMLElement;
  editor?: { editor: Editor | null; ctx: Context; download: () => unknown; saveAs: () => unknown; loadWhenReady?: () => Promise<void> };
  /** File ▸ New and the Blank tile (documents and spreadsheets). */
  /** `menu` names File ▸ New, the start screen's New button and its blank card; `bytes` makes the new file (PDF). */
  blank?: { menu: () => string; untitled: () => string; ext: string; bytes?: () => Uint8Array };
  /** Files the app opens by their whole name rather than an extension (DOC42: `Makefile`, `.gitignore`…). */
  accepts?: (name: string) => boolean;
};

export const fileApps: FileApp[] = [];
export const fileAppFor = (name: string) => fileApps.find((a) => a.extensions.includes(extension(name)))
  ?? fileApps.find((a) => a.accepts?.(name));

export async function openFile(file: OpenFile, app = fileAppFor(file.name)) {
  if (!app) {
    notify(t('files.unsupported', { extension: extension(file.name) }), 'warn');
    return;
  }
  navigate(app.id);
  if (!(await mayDiscard(app))) return;
  remember(app.id, file);
  app.renderRecent();
  await openEditor(app, file);
}

/** A new file, empty or in a slide theme (not added to the recent files: it is not on the device until downloaded). */
export async function createBlank(app: FileApp, options: { theme?: string } = {}) {
  if (!app.blank) return;
  navigate(app.id);
  if (!(await mayDiscard(app))) return;
  await openEditor(app, { name: `${app.blank.untitled()}.${app.blank.ext}`, bytes: app.blank.bytes?.() ?? new Uint8Array(), blank: true,
    ...options });
}

/** Before an editor with changes that were not downloaded is replaced or closed: asks whether to discard them. */
export async function mayDiscard(app: FileApp): Promise<boolean> {
  const open = app.editor;
  await open?.editor?.settle?.();
  if (app.editor !== open) return false;
  if (!open?.editor?.dirty?.()) return true;
  return await ask(t('edit.discard', { name: open.ctx.stem() + (open.ctx.kind ? `.${open.ctx.kind}` : '') }), t('edit.discardButton')) && app.editor === open;
}

export async function openPicked(input: HTMLInputElement, app: FileApp) {
  const picked = input.files?.[0];
  if (!picked) return;
  const file = { name: picked.name, bytes: new Uint8Array(await picked.arrayBuffer()) };
  input.value = '';
  await openFile(file, fileAppFor(file.name) ?? app);
}

type HomeTab = 'new' | 'recent';

/** A start-screen action in the left column: a label and, when it has one, the keyboard shortcut. */
function homeAction(label: string, iconName: string, className: string, run: () => unknown, keys?: string): HTMLButtonElement {
  const b = button(label, run, { icon: iconName, className });
  if (keys) b.append(el('span', { className: 'home-key', textContent: keys, dir: 'ltr' }));
  if (keys) b.setAttribute('aria-keyshortcuts', MAC ? 'Meta+O' : 'Control+O');
  return b;
}

/**
 * The start screen, the same in every app (DESIGN.md, "Start screen"). Left column: the app's icon and name, one line
 * about it, New… (primary) and Open…, the language picker at the bottom. Right: the tabs New (the blank card, then the
 * app's templates) and Recent (search and the recent files); Recent is chosen when there are recent files. The app that
 * creates nothing (Images, as on the Mac) has Open… as its primary action and only the recent files, under a heading.
 */
export function buildFileApp(app: FileApp) {
  const info = appInfo(app.id);
  app.input = el('input', { type: 'file', id: `file-input-${app.id}`, className: 'visually-hidden', tabIndex: -1,
    // Apps that also open files by name (DOC42: Makefile, .gitignore) cannot filter the picker by extension.
    accept: app.accepts ? '' : app.extensions.map((e) => `.${e}`).join(',') });
  app.input.addEventListener('change', () => openPicked(app.input, app));
  const pick = () => app.input.click();
  const blank = app.blank;

  // MARK: Left column
  const openAction = homeAction(t('menu.open'), 'open', `${blank ? 'outline-button' : 'pill-button'} home-open`, pick, shortcut('O'));
  const languageButton = el('button', { type: 'button', className: 'home-language language-button', title: t('app.language'),
    aria: { label: t('app.language') } }, icon('globe'),
  el('span', { textContent: LANGUAGES.find(([code]) => code === language)?.[1] ?? language }), icon('down', 'icon small'));
  dropdown(languageButton, languageItems, { label: t('app.language') });
  const side = el('aside', { className: 'home-side' },
    el('div', { className: 'app-title' }, appLogo(info.logo, 64),
      el('div', { className: 'app-title-text' }, el('h1', { textContent: info.name() }),
        el('p', { className: 'home-tagline', textContent: t(`home.about.${app.id}`) }))),
    el('div', { className: 'home-actions' },
      blank ? homeAction(blank.menu(), 'plus', 'pill-button home-new', () => createBlank(app)) : openAction,
      blank ? openAction : null),
    el('p', { className: 'home-formats', textContent: app.formats, dir: 'ltr' }),
    el('div', { className: 'home-side-end' }, languageButton));

  // MARK: Right side: New and Recent
  app.search = el('input', { type: 'search', placeholder: t('home.search'), aria: { label: t('home.search') } });
  const search = el('label', { className: 'search-field home-search' }, icon('search'), app.search);
  const list = el('ul', { className: 'recent-list' });
  const empty = el('p', { className: 'recent-empty' });
  const head = el('div', { className: 'recent-head', aria: { hidden: 'true' } },
    el('span', { className: 'recent-title', textContent: t('home.name') }),
    el('span', { className: 'col-when', textContent: t('home.opened') }),
    el('span', { className: 'col-size', textContent: t('home.size') }), el('span'));
  const recentPane = el('section', { id: `${app.id}-pane-recent`, className: 'home-pane recent-pane', dataset: { pane: 'recent' } },
    head, list, empty);

  let tabs: HTMLElement;
  let select = (_tab: HomeTab) => {};
  /** The tab the viewer picked on this visit of the start screen; until then it follows the recent files. */
  let picked: HomeTab | null = null;
  if (blank) {
    // As on the Mac: the blank card is named after the New action, with "Start with an empty file" under it.
    const blankCard = el('button', { type: 'button', className: 'new-card blank-tile', aria: { label: blank.menu() } },
      el('span', { className: 'new-card-art' }, el('span', { className: 'blank-sheet' }, icon('plus', 'icon blank-plus'))),
      el('span', { className: 'new-card-label', textContent: blank.menu() }),
      el('span', { className: 'new-card-text', textContent: t('home.startEmpty') }));
    blankCard.addEventListener('click', () => busy(blankCard, () => createBlank(app)));
    app.newPane = el('section', { id: `${app.id}-pane-new`, className: 'home-pane new-pane', dataset: { pane: 'new' } },
      el('div', { className: 'new-cards' }, blankCard));
    const order: HomeTab[] = ['new', 'recent'];
    const buttons = order.map((tab) => {
      const b = el('button', { type: 'button', role: 'tab', id: `${app.id}-tab-${tab}`, className: 'home-tab', dataset: { tab },
        textContent: tab === 'new' ? t('home.new') : t('home.recent'), aria: { controls: `${app.id}-pane-${tab}` } });
      b.addEventListener('click', () => { picked = tab; select(tab); });
      b.addEventListener('keydown', (e) => {
        const keys = rtl() ? ['ArrowLeft', 'ArrowRight'] : ['ArrowRight', 'ArrowLeft'];
        if (e.key !== keys[0] && e.key !== keys[1] && e.key !== 'Home' && e.key !== 'End') return;
        e.preventDefault();
        const next = e.key === 'Home' ? 'new' : e.key === 'End' ? 'recent' : tab === 'new' ? 'recent' : 'new';
        picked = next;
        select(next);
        buttons[order.indexOf(next)].focus();
      });
      return b;
    });
    tabs = el('div', { className: 'kit-segmented home-tabs', role: 'tablist', aria: { label: t('home.view') } }, ...buttons);
    for (const [pane, tab] of [[app.newPane, 'new'], [recentPane, 'recent']] as const) {
      pane.setAttribute('role', 'tabpanel');
      pane.setAttribute('aria-labelledby', `${app.id}-tab-${tab}`);
    }
    select = (tab) => {
      buttons.forEach((b, i) => {
        b.setAttribute('aria-selected', String(order[i] === tab));
        b.tabIndex = order[i] === tab ? 0 : -1;
      });
      app.newPane!.hidden = tab !== 'new';
      recentPane.hidden = tab !== 'recent';
      app.home.dataset.tab = tab;
    };
  } else {
    tabs = el('h2', { className: 'home-heading', id: `${app.id}-recent-heading`, textContent: t('home.recent') });
    recentPane.setAttribute('aria-labelledby', tabs.id);
  }

  // Images: thumbnails of the pictures still in this tab's memory (object URLs, released on the next render).
  let thumbnails: string[] = [];
  app.renderRecent = () => {
    const query = app.search.value.trim().toLocaleLowerCase();
    const mine = recentList().filter((r) => r.app === app.id);
    app.home.classList.toggle('no-recent-files', mine.length === 0);
    if (!picked) select(mine.length ? 'recent' : 'new');
    const shown = query ? mine.filter((r) => r.name.toLocaleLowerCase().includes(query)) : mine;
    thumbnails.forEach((url) => URL.revokeObjectURL(url));
    thumbnails = [];
    const thumbs = app.id === 'images' && shown.some((entry) => sessionFiles.has(recentKey(entry)));
    list.classList.toggle('thumbs', thumbs);
    head.hidden = thumbs;
    list.replaceChildren(...shown.map((entry) => {
      const bytes = thumbs ? sessionFiles.get(recentKey(entry)) : undefined;
      const url = bytes ? URL.createObjectURL(new Blob([bytes as BlobPart], { type: MIME[extension(entry.name)] ?? '' })) : undefined;
      if (url) thumbnails.push(url);
      return recentRow(app, entry, thumbs ? url ?? '' : undefined);
    }));
    empty.textContent = mine.length === 0 ? t('home.noRecent') : shown.length === 0 ? t('home.noMatch', { query: app.search.value.trim() }) : '';
    empty.hidden = shown.length > 0;
  };
  app.showHome = () => {
    picked = null;
    app.renderRecent();
  };
  app.search.addEventListener('input', app.renderRecent);

  app.home = el('div', { className: 'home' },
    topBar(),
    el('div', { className: 'home-body' }, side,
      el('main', { className: 'home-main' },
        el('div', { className: 'home-main-head' }, tabs, search),
        app.newPane, recentPane,
        el('p', { className: 'privacy-line' }, icon('lock'), el('span', { textContent: t('home.privacy') })))));
  app.editorHost = el('div', { className: 'editor', hidden: true });
  app.section = el('section', { id: app.id, className: `screen file-screen app-${info.logo}`, hidden: true },
    app.home, app.editorHost, app.input);
  $('app').append(app.section);
  app.showHome();
}

/** A row of the recent files; `thumbnail` (Images) draws the row as a card with the picture, or the app icon when ''. */
export function recentRow(app: FileApp, entry: Recent, thumbnail?: string): HTMLElement {
  const inMemory = sessionFiles.has(recentKey(entry));
  const picture = thumbnail ? el('img', { src: thumbnail, alt: '', decoding: 'async' }) : appLogo(appInfo(app.id).logo, thumbnail === undefined ? 22 : 40);
  const open = el('button', { type: 'button', className: 'recent-open', title: inMemory ? entry.name : t('home.reopen', { name: entry.name }) },
    el('span', { className: thumbnail === undefined ? 'recent-icon' : 'recent-icon recent-thumb' }, picture),
    el('span', { className: 'recent-name' }, el('span', { className: 'name', textContent: entry.name, dir: 'auto' }),
      el('span', { className: 'recent-meta', textContent: `${whenText(entry.at)} · ${bytesText(entry.size)}` })),
    el('span', { className: 'col-when', textContent: whenText(entry.at) }),
    el('span', { className: 'col-size', textContent: bytesText(entry.size) }));
  const reopen = () => {
    const bytes = sessionFiles.get(recentKey(entry));
    if (bytes) return openFile({ name: entry.name, bytes }, app);
    // The browser gives a page no access to a file it has not been handed again.
    notify(t('home.reopen', { name: entry.name }));
    app.input.click();
  };
  open.addEventListener('click', () => attempt(reopen));
  const more = el('button', { type: 'button', className: 'icon-button recent-more', title: t('recent.actions', { name: entry.name }),
    aria: { label: t('recent.actions', { name: entry.name }) } }, icon('more'));
  dropdown(more, () => [
    { label: t('menu.open'), icon: 'folder', run: reopen },
    { label: t('recent.remove'), icon: 'close', run: () => { forget(entry); app.renderRecent(); } },
  ], { alignEnd: true });
  return el('li', { className: 'recent-row' }, open, more);
}

export async function closeEditor(app: FileApp) {
  if (!(await mayDiscard(app))) return;
  app.editor?.editor?.dispose?.();
  app.editor = undefined;
  closeMenus(0);
  app.editorHost.replaceChildren();
  app.editorHost.hidden = true;
  app.home.hidden = false;
  app.showHome();
}

/** Both the menu and the chat resolve callbacks from the currently open editor. */
export function menuActions(specs: MenuSpec[]): EditorAction[] {
  const result: EditorAction[] = [];
  function visit(items: MenuItem[], path: string[]) {
    for (const item of items) {
      if (!('label' in item) || item.disabled) continue;
      const parts = [...path, item.hint ? item.label + ' (' + item.hint + ')' : item.label];
      if (item.submenu) visit(item.submenu(), parts);
      else if (item.run) {
        const label = parts.join(' › ');
        result.push({id: item.actionId ?? label, label, gesture:item.gesture, run:item.run});
      }
    }
  }
  for (const menu of specs) visit(menu.items(), [menu.label]);
  return result;
}

export async function openEditor(app: FileApp, file: OpenFile) {
  app.editor?.editor?.dispose?.();
  const info = appInfo(app.id);
  const kind = extension(file.name);
  const formatName = kind ? `.${kind}` : file.name;
  const nameInput = el('input', { className: 'file-name', value: stem(file.name), spellcheck: false, aria: { label: t('editor.fileName') } });
  nameInput.size = Math.max(4, Math.min(40, nameInput.value.length + 1));
  let previousName = nameInput.value;
  const fitName = () => { nameInput.size = Math.max(4, Math.min(40, nameInput.value.length + 1)); };
  nameInput.addEventListener('focus', () => { previousName = nameInput.value; });
  nameInput.addEventListener('input', fitName);
  nameInput.addEventListener('blur', () => {
    nameInput.value = nameInput.value.trim() || previousName;
    fitName();
  });
  nameInput.addEventListener('keydown', (e) => {
    if (e.key === 'Enter' || e.key === 'Escape') {
      if (e.isComposing) return;
      if (e.key === 'Escape') nameInput.value = previousName;
      nameInput.blur();
    }
  });
  const saveState = el('span', { className: 'save-state', role: 'status' });
  const ctx: Context = {
    file, kind,
    assistantActions: () => {
      if (app.editor !== state) return [];
      return [
        {id:'rename_file', label:t('menu.rename'), value:'New base name, without the extension', run:name => {
          if (!name?.trim() || name.length>255 || /[\x00-\x1f/\\]/.test(name)) throw new Error('Invalid file name.');
          nameInput.value=name.trim();
          nameInput.dispatchEvent(new Event('input'));
        }},
        ...(state.editor?.assistantActions?.() ?? []), ...menuActions(specs())
      ];
    },
    stem: () => nameInput.value.trim() || stem(file.name),
    // Names without an extension (Makefile, .gitignore) download under their own name.
    save: (data, ext) => download(data, ext ? `${ctx.stem()}.${ext}` : ctx.stem(), MIME[ext] ?? 'application/octet-stream'),
    print: () => printEditor(app),
    changed: () => render(),
    showSidebar: shown => {
      dockedPanels.sidebar = shown;
      if (compact.matches && (shown || overlayPanel === 'sidebar')) overlayPanel = shown ? 'sidebar' : undefined;
      syncPanels();
    },
  };
  const downloadOriginal = () => ctx.save(file.bytes, kind);
  // Download in the file's own format: the edited content once the editor edits, otherwise the file as opened.
  const downloadCurrent = (): unknown => (state.editor?.saveAs?.note ? saveAs() : (state.editor?.download ?? downloadOriginal)());
  // Save As… (DOC42): the format list with the loss line; the own format is Download under the chosen name, another
  // format is downloaded converted and then becomes the open file (name, format badge and tools follow it).
  const saveAs = async (): Promise<unknown> => {
    const spec = state.editor?.saveAs;
    if (!spec || app.editor !== state) return;
    await state.editor?.settle?.();
    const choice = await saveAsDialog(spec, ctx.stem(), kind ? `${ctx.stem()}.${kind}` : ctx.stem());
    if (!choice || app.editor !== state) return;
    if (spec.formats.find((f) => f.ext === choice.ext)?.copy) {
      // PDF: written as a copy under the chosen name; the open file keeps its name, format and unsaved state.
      const bytes = await spec.write(choice.ext);
      if (bytes && app.editor === state) download(bytes, `${choice.stem}.${choice.ext}`, MIME[choice.ext] ?? 'application/octet-stream');
      return;
    }
    nameInput.value = choice.stem;
    fitName();
    if (choice.ext === spec.current && !spec.note) return downloadCurrent();
    const bytes = await spec.write(choice.ext);
    if (!bytes || app.editor !== state) return;
    const name = choice.ext ? `${choice.stem}.${choice.ext}` : choice.stem;
    ctx.save(bytes, choice.ext);
    if (fileAppFor(name) === app) await openEditor(app, { name, bytes });
  };
  const state: NonNullable<FileApp['editor']> = { editor: null, ctx, download: downloadCurrent, saveAs };
  app.editor = state;
  const pick = () => app.input.click();
  const close = () => closeEditor(app);

  const home = el('button', { type: 'button', className: 'logo-button', title: t('bar.home', { app: info.name() }),
    aria: { label: t('bar.home', { app: info.name() }) } }, appLogo(info.logo, 30));
  home.addEventListener('click', () => attempt(close));
  const back = el('button', { type: 'button', className: 'icon-button back-button', title: t('bar.back', { app: info.name() }),
    aria: { label: t('bar.back', { app: info.name() }) } }, icon(rtl() ? 'next' : 'back'));
  back.addEventListener('click', () => attempt(close));
  const downloadPill = el('button', { type: 'button', className: 'download-pill', title: `${t('menu.download')} (${formatName})` },
    icon('download'), el('span', { textContent: t('editor.download') }));
  downloadPill.addEventListener('click', () => busy(downloadPill, downloadCurrent));
  const more = el('button', { type: 'button', className: 'icon-button overflow-button', title: t('bar.more'), aria: { label: t('bar.more') } }, icon('more'));
  const commandSearch = el('button', { type: 'button', className: 'icon-button find-command',
    title: `${t('bar.findCommand')} (${MAC ? '⇧⌘K' : 'Alt+Q'})`,
    aria: { label: t('bar.findCommand'), keyshortcuts: MAC ? 'Meta+Shift+K' : 'Alt+Q' } }, icon('search'));
  const availableCommands = () => app.editor === state && current === app.id ? menuActions(specs()) : [];
  commandSearch.onclick = event => searchCommands(availableCommands,
    event.detail === 0 && document.activeElement instanceof HTMLElement ? document.activeElement : commandSearch);
  const titleRow = el('div', { className: 'title-row' }, nameInput,
    el('span', { className: 'format-badge', textContent: formatName, dir: 'ltr' }));
  const privacy = el('span', { className: 'privacy-state' }, icon('lock'), el('span', { textContent: t('editor.onDevice') }));
  const actions = el('div', { className: 'editor-actions' });
  const bar = el('div', { className: 'menubar-slot' });
  const toolbar = el('div', { className: 'toolbar', role: 'toolbar', aria: { label: t('editor.toolbar') } });
  const body = el('div', { className: 'editor-body' }, el('div', { className: 'loading' }, el('span', { className: 'spinner' }),
    el('span', { textContent: t('files.opening', { name: file.name }) })));

  const fileMenu = (): MenuItem[] => {
    const editor = state.editor;
    const exports: MenuItem[] = (editor?.exports ?? []).map((x) => ({ label: x.label, hint: `.${x.ext}`, actionId:'export_'+x.ext, run: x.run }));
    const extra: MenuItem[] = (editor?.extraExports ?? []).map((x) => ({ label: x.label, run: x.run }));
    const downloadAs = [...exports, ...(exports.length && extra.length ? [SEP] : []), ...extra];
    return [
      ...(app.blank ? [{ label: app.blank.menu(), gesture: true, icon: 'newFile', run: () => createBlank(app) }] : []),
      { label: t('menu.open'), gesture: true, icon: 'folder', shortcut: shortcut('O'), run: pick },
      SEP,
      { label: t('menu.download'), hint: formatName, icon: 'download', actionId:'download', shortcut: shortcut('S'), run: downloadCurrent, disabled: !editor },
      editor?.saveAs
        ? { label: t('menu.saveAs'), icon: 'download', actionId: 'save_as', shortcut: MAC ? '⇧⌘S' : 'Ctrl+Shift+S', run: saveAs }
        : { label: t('menu.downloadAs'), submenu: () => downloadAs, disabled: !downloadAs.length },
      { label: t('menu.rename'), icon: 'rename', run: () => { nameInput.focus(); nameInput.select(); }, disabled: !editor },
      ...(editor?.fileItems?.length || editor?.printable ? [SEP] : []),
      ...(editor?.fileItems ?? []),
      ...(editor?.printable ? [{ label: t('menu.print'), icon: 'print', actionId:'print', shortcut: shortcut('P'), run: ctx.print }] : []),
      SEP,
      { label: t('files.close'), gesture: true, icon: 'close', run: close },
    ];
  };
  const helpMenu = (): MenuItem[] => [
    { label: t('app.site'), icon: 'info', run: showAbout },
    { label: t('menu.website'), gesture: true, icon: 'external', run: () => window.open(`/${language}/`, '_blank', 'noopener') },
  ];
  const specs = (): MenuSpec[] => [
    { label: t('menu.file'), items: fileMenu },
    ...(state.editor?.menus ?? []),
    { label: t('menu.help'), items: helpMenu },
  ];
  // Phone: the same commands in one overflow menu, grouped under the menu names.
  dropdown(more, () => specs().flatMap((spec, i) => [...(i ? [SEP] : []), { heading: spec.label }, ...spec.items()]),
    { alignEnd: true, label: t('bar.more') });

  const render = () => {
    const editor = state.editor;
    bar.replaceChildren(menubar(specs()));
    actions.replaceChildren(...(editor?.actions ?? []), commandSearch, downloadPill, more);
    commandSearch.disabled = !editor;
    downloadPill.disabled = !editor;
    titleRow.querySelector('.read-only')?.remove();
    if (editor?.badge) titleRow.append(el('span', { className: 'read-only', textContent: editor.badge.text, title: editor.badge.title }));
    titleRow.append(privacy);
    // "Edited" until the changes are downloaded, then "Saved"; nothing before the first edit.
    const edited = !!editor?.edited?.();
    const dirty = !!editor?.dirty?.();
    saveState.textContent = edited ? t(dirty ? 'edit.edited' : 'edit.saved') : '';
    saveState.className = `save-state${dirty ? ' dirty' : ''}`;
    saveState.hidden = !edited;
    titleRow.append(saveState);
    // The strip: runs of tools between separators become capsule groups, as in the macOS apps.
    const groups: HTMLElement[] = [];
    let group: HTMLElement | null = null;
    const items: (HTMLElement | 'sep')[] = [
      ...(editor?.sidebar ? [panelButtons.sidebar, 'sep' as const] : []),
      ...(editor?.toolbar ?? []),
      ...(editor?.inspector ? ['sep' as const, el('span', { className: 'strip-spacer' }), panelButtons.inspector] : []),
    ];
    for (const item of items) {
      if (item === 'sep') { group = null; continue; }
      if (item.classList.contains('strip-spacer')) { groups.push(item); group = null; continue; }
      if (!group) { group = el('div', { className: 'tool-group' }); groups.push(group); }
      group.append(item);
    }
    toolbar.replaceChildren(...groups);
    toolbar.hidden = !editor || items.length === 0;
  };
  // Docked panels remember the user's preference. A narrower workspace opens one overlay at a time.
  type Panel = 'sidebar' | 'inspector';
  const compact = matchMedia('(max-width: 760px)');
  const panelKey = (side: Panel) => `off42.panel.${app.id}.${side}`;
  const dockedByDefault = (side: Panel) => {
    try { return localStorage.getItem(panelKey(side)) !== '0'; } catch { return true; }
  };
  const dockedPanels = { sidebar: dockedByDefault('sidebar'), inspector: dockedByDefault('inspector') };
  let overlayPanel: Panel | undefined;
  const workspace = el('div', { className: 'workspace' });
  const panelToggle = (side: Panel) => {
    const label = t(side === 'sidebar' ? 'kit.sidebar' : 'kit.inspector');
    const b = el('button', { type: 'button', className: `tool strip-panel-toggle ${side}`, title: label, aria: { label, pressed: 'false' } },
      icon(side === 'sidebar' ? 'panel' : 'inspector'));
    b.addEventListener('click', () => {
      if (compact.matches) overlayPanel = overlayPanel === side ? undefined : side;
      else {
        dockedPanels[side] = !dockedPanels[side];
        try { localStorage.setItem(panelKey(side), dockedPanels[side] ? '1' : '0'); } catch { /* storage unavailable */ }
      }
      syncPanels();
    });
    return b;
  };
  const panelButtons = { sidebar: panelToggle('sidebar'), inspector: panelToggle('inspector') };
  const syncPanels = () => {
    for (const side of ['sidebar', 'inspector'] as const) {
      const shown = !!state.editor?.[side] && (compact.matches ? overlayPanel === side : dockedPanels[side]);
      workspace.classList.toggle(`with-${side}`, shown);
      panelButtons[side].setAttribute('aria-pressed', String(shown));
    }
  };
  const layoutChanged = () => { overlayPanel = undefined; syncPanels(); };

  app.editorHost.replaceChildren(
    el('header', { className: 'editor-bar' }, back, home,
      el('div', { className: 'editor-titles' }, titleRow, bar), actions),
    toolbar, body);
  app.home.hidden = true;
  app.editorHost.hidden = false;
  render();

  const load = async () => {
    delete state.loadWhenReady;
    try {
      const editor = await app.view(ctx);
      if (app.editor !== state) return editor.dispose?.();
      state.editor = editor;
      const center = el('div', { className: 'workspace-center' }, editor.body);
      workspace.replaceChildren(
        ...(editor.sidebar ? [el('aside', { className: 'workspace-sidebar', aria: { label: t('kit.sidebar') } }, editor.sidebar)] : []),
        center,
        ...(editor.inspector ? [el('aside', { className: 'workspace-inspector', aria: { label: t('kit.inspector') } }, editor.inspector)] : []));
      if (editor.sidebar || editor.inspector) {
        syncPanels();
        compact.addEventListener('change', layoutChanged);
        const dispose = editor.dispose;
        editor.dispose = () => { compact.removeEventListener('change', layoutChanged); dispose?.(); };
      }
      body.replaceChildren(editor.sidebar || editor.inspector ? workspace : editor.body);
      if (!editor.assistant) {
        const kinds = {documents:'document_view', spreadsheets:'spreadsheet_view', presentations:'presentation', images:'image', pdf:'pdf'} as const;
        const kind = kinds[app.id as keyof typeof kinds];
        if (kind) {
          const panel = surfaceAssistant({kind, actions:ctx.assistantActions, snapshot:() => ({
            filename:ctx.stem() + (ctx.kind ? '.' + ctx.kind : ''), view:editor.assistantState?.() ?? {badge:editor.badge?.text}
          })});
          const dispose = editor.dispose;
          editor.dispose = () => { panel.dispose(); dispose?.(); };
          editor.assistant = panel.element;
        }
      }
      if (editor.assistant) {
        body.append(editor.assistant);
        const unlift = liftAssistant(body, editor.assistant);
        const dispose = editor.dispose;
        editor.dispose = () => { unlift(); dispose?.(); };
      }
      render();
    } catch (error) {
      if (app.editor !== state) return;
      body.replaceChildren(el('div', { className: 'canvas failed' }, el('div', { className: 'failed-box' },
        icon('warn', 'icon big'), el('h2', { textContent: t('files.failed') }),
        el('p', { className: 'error-text', textContent: message(error) }),
        button(t('files.openFile'), pick, { icon: 'folder', className: 'pill-button' }))));
    }
  };
  if (document.body.dataset.ready) await load();
  else state.loadWhenReady = load;
}

/**
 * The Save As dialog: the file name, the format list (the current format chosen) and, for a format that drops some of
 * the file's formatting, one line saying what is lost (for PDF: that the window stays with `fileName`). The name's extension follows the format. Resolves with the
 * choice, or null when cancelled.
 */
function saveAsDialog(spec: SaveAs, name: string, fileName: string): Promise<{ stem: string; ext: string } | null> {
  return new Promise((resolve) => {
    const title = t('menu.saveAs').replace(/…$/, '');
    const nameInput = el('input', { type: 'text', value: name, spellcheck: false, className: 'save-as-name', aria: { label: t('editor.fileName') } });
    const ext = el('span', { className: 'save-as-ext', dir: 'ltr' });
    const select = el('select', { className: 'save-as-format', aria: { label: t('stats.format') } },
      ...spec.formats.map((f) => el('option', { value: f.ext, textContent: f.ext ? `${f.label} (.${f.ext})` : f.label })));
    select.value = spec.current;
    const note = spec.note ? el('p', { className: 'save-as-note', textContent: spec.note }) : null;
    const loss = el('p', { className: 'save-as-loss', role: 'status' });
    const show = () => {
      const format = spec.formats.find((f) => f.ext === select.value);
      ext.textContent = select.value ? `.${select.value}` : '';
      const line = format?.copy ? t('doc.lossPdf', { file: fileName }) : format?.loss;
      loss.textContent = line ?? '';
      loss.hidden = !line;
    };
    select.addEventListener('change', show);
    show();
    const ok = el('button', { type: 'submit', className: 'pill-button', textContent: t('saveAs.save') });
    const cancel = el('button', { type: 'button', className: 'tool with-text', textContent: t('common.cancel') });
    const form = el('form', { className: 'slide-dialog-form' }, el('h2', { textContent: title }),
      el('label', { className: 'text-dialog-row' }, el('span', { textContent: t('editor.fileName') }),
        el('span', { className: 'save-as-file' }, nameInput, ext)),
      el('label', { className: 'text-dialog-row' }, el('span', { textContent: t('stats.format') }), select),
      note, loss, el('div', { className: 'dialog-actions' }, cancel, ok));
    const dialog = el('dialog', { className: 'slide-dialog text-dialog save-as-dialog', aria: { label: title } }, form);
    let result: { stem: string; ext: string } | null = null;
    dialog.addEventListener('close', () => {
      dialog.remove();
      resolve(result);
    });
    cancel.onclick = () => dialog.close();
    form.onsubmit = (e) => {
      e.preventDefault();
      result = { stem: nameInput.value.trim() || name, ext: select.value };
      dialog.close();
    };
    document.body.append(dialog);
    dialog.showModal();
    select.focus();
  });
}

/** Keeps the assistant's launcher above the editor's status bar (the view buttons and zoom stay uncovered). */
function liftAssistant(body: HTMLElement, chat: HTMLElement) {
  const bars = [...body.querySelectorAll<HTMLElement>('.status-bar')];
  if (!bars.length) return () => {};
  const place = () => {
    const bottom = body.getBoundingClientRect().bottom;
    const lift = Math.max(0, ...bars.filter((b) => b.offsetParent).map((b) => bottom - b.getBoundingClientRect().top));
    chat.style.bottom = lift ? `${Math.ceil(lift)}px` : '';
  };
  const observer = new ResizeObserver(place);
  bars.forEach((b) => observer.observe(b));
  observer.observe(body);
  place();
  return () => observer.disconnect();
}

// MARK: - Printing: the editor puts printable content in #print-root, print CSS hides everything else.

let printRequest = 0;
export async function printEditor(app: FileApp) {
  const state = app.editor;
  const request = ++printRequest;
  const stillCurrent = () => request === printRequest && app.editor === state && current === app.id;
  let content;
  try {
    content = await state?.editor?.printable?.(stillCurrent);
  } catch (error) {
    notify(message(error), 'warn');
    return;
  }
  if (!content || !stillCurrent()) return;
  $('print-root').className = `print-root app-${appInfo(app.id).logo}`;
  $('print-root').replaceChildren(content);
  document.documentElement.classList.add('printing');
  window.print();
}

window.addEventListener('afterprint', () => {
  document.documentElement.classList.remove('printing');
  $('print-root').replaceChildren();
});

// MARK: - Shared editor pieces

/** A zoom menu button for the toolbar plus View menu commands. `0` means "fit" where `fit` is offered. */
export function zoomControl(levels: number[], initial: number, apply: (zoom: number) => void, fit = false) {
  let value = initial;
  const label = el('span', { className: 'zoom-label' });
  const button = el('button', { type: 'button', className: 'tool with-text zoom-button', title: t('menu.zoom'), aria: { label: t('menu.zoom') } },
    label, icon('down', 'icon small'));
  const set = (zoom: number) => {
    value = zoom;
    label.textContent = zoom === 0 ? t('menu.fit') : percent(zoom);
    apply(zoom);
  };
  const step = (direction: number) => {
    const now = value === 0 ? 100 : value;
    const next = direction > 0 ? levels.find((z) => z > now) : [...levels].reverse().find((z) => z < now);
    if (next) set(next);
  };
  dropdown(button, () => [
    ...(fit ? [{ label: t('menu.fit'), checked: value === 0, radio: true, run: () => set(0) }] : []),
    ...levels.map((z) => ({ label: percent(z), checked: value === z, radio: true, run: () => set(z) })),
  ], { label: t('menu.zoom') });
  set(initial);
  return {
    button,
    action: (): EditorAction => ({id:'set_zoom', label:t('menu.zoom'), value:[...(fit ? [0] : []), ...levels].join(', '),
      run:input => {
        const target=Number(input);
        if (!(fit && target===0) && !levels.includes(target)) throw new Error('Unsupported zoom level.');
        set(target);
      }}),
    items: (): MenuItem[] => [
      { label: t('menu.zoomIn'), icon: 'zoomIn', run: () => step(1), disabled: value !== 0 && value >= levels.at(-1)! },
      { label: t('menu.zoomOut'), icon: 'zoomOut', run: () => step(-1), disabled: value !== 0 && value <= levels[0] },
      fit ? { label: t('menu.fit'), checked: value === 0, radio: true, run: () => set(0) }
        : { label: t('menu.actualSize'), checked: value === 100, radio: true, run: () => set(100) },
    ],
  };
}

export function fullScreenItem(): MenuItem[] {
  if (!document.fullscreenEnabled) return [];
  return [{ label: t('menu.fullScreen'), gesture: true, icon: 'fullscreen', checked: !!document.fullscreenElement,
    run: () => (document.fullscreenElement ? document.exitFullscreen() : document.documentElement.requestFullscreen()) }];
}

// MARK: - Edit sessions
//
// An open document or workbook lives in the engine as an edit session (crates/edit42 through off42-wasm). Every
// change is a command sent to it, one request per user action (one Undo step); the page redraws from the
// session's snapshot. Requests run one after another, so fast typing cannot overtake a pending change.

export class EditSession {
  private queue: Promise<unknown> = Promise.resolve();
  /** Whether a command has changed anything in this session (Download then saves instead of returning the file). */
  edited = false;
  revision = 0;
  status = { canUndo: false, canRedo: false, dirty: false };

  private constructor(readonly id: number) {}

  static async open(file: OpenFile, kind: 'document' | 'spreadsheet', format: string) {
    return new EditSession(file.blank ? await call<number>('editNew', kind) : await call<number>('editOpen', file.bytes, format));
  }

  /** Runs `task` after every task queued before it. */
  run<T>(task: () => Promise<T>): Promise<T> {
    const next = this.queue.then(task, task);
    this.queue = next.catch(() => undefined);
    return next;
  }

  async apply<T = unknown>(request: unknown): Promise<T> {
    const result = await json<T>('editApply', this.id, JSON.stringify(request));
    this.edited = true;
    this.revision++;
    return result;
  }

  async undo() {
    const result = await json<typeof this.status & { changed: boolean }>('editUndo', this.id);
    if (result.changed) this.revision++;
    this.status = { canUndo: result.canUndo, canRedo: result.canRedo, dirty: result.dirty };
    return result;
  }

  async redo() {
    const result = await json<typeof this.status & { changed: boolean }>('editRedo', this.id);
    if (result.changed) this.revision++;
    this.status = { canUndo: result.canUndo, canRedo: result.canRedo, dirty: result.dirty };
    return result;
  }

  async snapshot<T extends { canUndo: boolean; canRedo: boolean; dirty: boolean }>(options: object = {}): Promise<T> {
    const snap = await json<T>('editSnapshot', this.id, JSON.stringify(options));
    this.status = { canUndo: snap.canUndo, canRedo: snap.canRedo, dirty: snap.dirty };
    return snap;
  }

  save(ext: string, dropPackageParts = false) {
    return call<Uint8Array>('editSave', this.id, ext, dropPackageParts);
  }

  async markSaved() {
    await call('editMarkSaved', this.id);
    this.status = { ...this.status, dirty: false };
  }

  close() {
    this.revision++;
    call('editClose', this.id).catch(() => {});
  }
}

export function editorAssistant(kind: 'document' | 'spreadsheet', session: EditSession, ctx: Context,
  context: () => { selection: AssistantSelection; sheet?: number }, redraw: () => Promise<void>) {
  return fileAssistant({
    kind, actions:ctx.assistantActions,
    start: () => {
      const target = context();
      return session.run(async () => ({
        draft: await call<number>('editFork', session.id), version: session.revision, ...target,
      }));
    },
    commit: (commands, version, signal) => session.run(async () => {
      signal.throwIfAborted();
      if (version !== session.revision) throw new Error('ai.stale');
      if (commands.length) {
        await session.apply(commands);
        await redraw();
      }
    }),
  });
}

/** Undo and Redo toolbar buttons and Edit menu items that follow a session's state. */
export function historyControls(session: EditSession, undo: () => unknown, redo: () => unknown) {
  const undoButton = tool('undo', `${t('edit.undo')} (${shortcut('Z')})`, undo);
  const redoButton = tool('redo', `${t('edit.redo')} (${MAC ? '⇧⌘Z' : 'Ctrl+Y'})`, redo);
  return {
    buttons: [undoButton, redoButton],
    update: () => {
      undoButton.disabled = !session.status.canUndo;
      redoButton.disabled = !session.status.canRedo;
    },
    items: (): MenuItem[] => [
      { label: t('edit.undo'), icon: 'undo', shortcut: shortcut('Z'), run: undo, disabled: !session.status.canUndo },
      { label: t('edit.redo'), icon: 'redo', shortcut: MAC ? '⇧⌘Z' : 'Ctrl+Y', run: redo, disabled: !session.status.canRedo },
    ],
  };
}

/** A toolbar toggle (aria-pressed) that runs its action without stealing the editing focus. */
export function toggleTool(iconName: string, label: string, action: () => unknown): HTMLButtonElement {
  const b = tool(iconName, label, action);
  b.setAttribute('aria-pressed', 'false');
  b.addEventListener('mousedown', (e) => e.preventDefault());
  return b;
}

export const isMod = (e: KeyboardEvent) => (MAC ? e.metaKey : e.ctrlKey) && !e.altKey;
