// DOC42's views (DESIGN.md, "Document views"): Pages (laid out as printed), Continuous (the same formatted document
// flowing to the window's width) and Text (the file's own text). Each format offers only the views that make sense
// for it — Word/OpenDocument/RTF: Pages and Continuous; Markdown/HTML: Continuous and Text; plain-text and source
// files: Text only. The buttons sit at the end of the status bar, just before the zoom; ⌘/Ctrl+1, 2, 3 choose them.
import { el } from '../dom';
import { t } from '../i18n';
import { icon } from '../icons';
import { type MenuItem } from '../shell/ui';
import { MAC, rtl } from '../shell/util';

export type DocView = 'pages' | 'continuous' | 'text';
const ORDER: DocView[] = ['pages', 'continuous', 'text'];
const ICONS: Record<DocView, string> = { pages: 'file', continuous: 'continuous', text: 'code' };
const KEYS: Record<DocView, string> = { pages: '1', continuous: '2', text: '3' };
/** Browsers keep ⌘/Ctrl+1…8 for switching tabs, so the web views take ⌥⌘ / Ctrl+Alt with the digit
 *  (the desktop apps use plain ⌘/Ctrl+1, 2, 3). */
const viewShortcut = (key: string) => (MAC ? `⌥⌘${key}` : `Ctrl+Alt+${key}`);
const isViewKey = (e: KeyboardEvent) => (MAC ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey) && e.altKey && !e.shiftKey;
export const viewLabel = (view: DocView) => t(view === 'pages' ? 'doc.pages' : view === 'continuous' ? 'doc.continuous' : 'doc.textTab');

/** The kinds of document whose last chosen view is remembered (this browser only). */
export type ViewGroup = 'paged' | 'markup';
const viewKey = (group: ViewGroup) => `off42.documents.view.${group}`;

/** The view a document of this group opens in: the last one chosen, when this format offers it, else `fallback`. */
export function rememberedView(group: ViewGroup, views: DocView[], fallback: DocView): DocView {
  try {
    const stored = localStorage.getItem(viewKey(group)) as DocView | null;
    return stored && views.includes(stored) ? stored : fallback;
  } catch {
    return fallback;
  }
}

/**
 * The view buttons (radio group, `null` when the format has a single view), the View menu items and the keyboard
 * shortcuts. `onChange` switches the editor; `set` only shows a view the editor chose itself.
 */
export function viewSwitch(views: DocView[], initial: DocView, group: ViewGroup | null, onChange: (view: DocView) => void) {
  const shown = ORDER.filter((v) => views.includes(v));
  let value = initial;
  const choose = (view: DocView) => {
    if (!shown.includes(view)) return;
    if (group) {
      try { localStorage.setItem(viewKey(group), view); } catch { /* storage unavailable */ }
    }
    if (view !== value) onChange(view);
  };
  const buttons = shown.map((view) => {
    const label = viewLabel(view);
    const b = el('button', { type: 'button', role: 'radio', className: 'doc-view-button', title: `${label} (${viewShortcut(KEYS[view])})`,
      dataset: { view }, aria: { label, keyshortcuts: `${MAC ? 'Meta' : 'Control'}+Alt+${KEYS[view]}` } },
    icon(ICONS[view]));
    b.addEventListener('mousedown', (e) => e.preventDefault());
    b.addEventListener('click', () => choose(view));
    return b;
  });
  const element = shown.length > 1
    ? el('div', { className: 'doc-view-switch', role: 'radiogroup', aria: { label: t('menu.view') } }, ...buttons) : null;
  const set = (view: DocView) => {
    value = view;
    buttons.forEach((b, i) => {
      b.setAttribute('aria-checked', String(shown[i] === view));
      b.tabIndex = shown[i] === view ? 0 : -1;
    });
  };
  element?.addEventListener('keydown', (e) => {
    const [forward, back] = rtl() ? ['ArrowLeft', 'ArrowRight'] : ['ArrowRight', 'ArrowLeft'];
    const step = e.key === forward || e.key === 'ArrowDown' ? 1 : e.key === back || e.key === 'ArrowUp' ? -1 : 0;
    if (!step) return;
    e.preventDefault();
    const next = shown[(shown.indexOf(value) + step + shown.length) % shown.length];
    choose(next);
    buttons[shown.indexOf(next)].focus();
  });
  set(initial);
  return {
    element,
    set,
    /** View menu: one radio item per view this format offers (none when it has only one). */
    items: (): MenuItem[] => shown.length > 1
      ? shown.map((view) => ({ label: viewLabel(view), radio: true, checked: value === view, shortcut: viewShortcut(KEYS[view]), run: () => choose(view) }))
      : [],
    /** ⌥⌘ / Ctrl+Alt + 1, 2, 3; true when the key chose a view of this format. */
    key: (e: KeyboardEvent) => {
      if (!isViewKey(e) || shown.length < 2) return false;
      const view = ORDER.find((v) => `Digit${KEYS[v]}` === e.code || `Numpad${KEYS[v]}` === e.code);
      if (!view || !shown.includes(view)) return false;
      choose(view);
      return true;
    },
  };
}

/** The status bar under a document: `start` on the left, then the view buttons and the zoom at the end. */
export function statusBar(start: (Node | null)[], end: (Node | null)[]) {
  return el('div', { className: 'doc-status status-bar' }, ...start, el('span', { className: 'doc-status-space' }), ...end);
}
