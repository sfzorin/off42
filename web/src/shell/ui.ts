// Shared controls: snackbar, buttons, dialogs, menus, menu bar.
import { el } from '../dom';
import { t } from '../i18n';
import { appLogo, icon } from '../icons';
import { $, message, rtl } from './util';

// MARK: - Snackbar: one message at a time, bottom start, replaced by the next one.

export let snackTimer: ReturnType<typeof setTimeout> | undefined;

export function notify(text: string, kind: 'info' | 'warn' = 'info') {
  const bar = $('snackbar');
  const close = el('button', { type: 'button', className: 'snack-close', title: t('files.close'), aria: { label: t('files.close') } }, icon('close'));
  close.addEventListener('click', () => (bar.hidden = true));
  bar.replaceChildren(kind === 'warn' ? icon('warn') : '', el('span', { className: 'snack-text', textContent: text }), close);
  bar.className = `snackbar ${kind}`;
  bar.hidden = false;
  void bar.offsetWidth; // restart the entrance animation
  bar.classList.add('show');
  clearTimeout(snackTimer);
  snackTimer = setTimeout(() => (bar.hidden = true), kind === 'warn' ? 9000 : 4500);
}

export function errorNote(text: string): HTMLElement {
  return el('div', { className: 'error-note' }, icon('warn'), el('span', { textContent: text }));
}

/** A button with an optional icon; async handlers show a busy state and report errors in the snackbar. */
export function button(label: string, onClick: () => unknown, options: { icon?: string; title?: string; className?: string } = {}) {
  const b = el('button', { type: 'button', className: options.className ?? 'outline-button' });
  if (options.icon) b.append(icon(options.icon));
  if (label) b.append(el('span', { textContent: label }));
  if (options.title) {
    b.title = options.title;
    b.setAttribute('aria-label', options.title);
  }
  b.addEventListener('click', () => busy(b, onClick));
  return b;
}

export async function busy(b: HTMLButtonElement, action: () => unknown) {
  if (b.classList.contains('busy')) return;
  b.classList.add('busy');
  b.setAttribute('aria-busy', 'true');
  try {
    await action();
  } catch (error) {
    notify(message(error), 'warn');
  } finally {
    b.classList.remove('busy');
    b.removeAttribute('aria-busy');
  }
}

export async function attempt(action: () => unknown) {
  try {
    await action();
  } catch (error) {
    notify(message(error), 'warn');
  }
}

/** A toolbar button: icon (and optional text), with its name as tooltip and accessible label. */
export function tool(iconName: string, label: string, action: () => unknown, text?: string | HTMLElement): HTMLButtonElement {
  const b = el('button', { type: 'button', className: `tool${text ? ' with-text' : ''}`, title: label, aria: { label },
    dataset: { tool: iconName } }, icon(iconName));
  if (text) b.append(typeof text === 'string' ? el('span', { textContent: text }) : text);
  b.addEventListener('click', () => busy(b, action));
  return b;
}

export const separator = () => el('span', { className: 'tool-sep', role: 'separator' });

// MARK: - Dialogs

export function setupDialog(dialog: HTMLDialogElement) {
  dialog.querySelectorAll('[data-close]').forEach((b) => b.addEventListener('click', () => dialog.close()));
  // A click on the backdrop (outside the dialog box) closes it.
  dialog.addEventListener('click', (e) => {
    if (e.target !== dialog) return;
    const r = dialog.getBoundingClientRect();
    if (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom) dialog.close();
  });
}

export function ask(text: string, ok: string): Promise<boolean> {
  const dialog = $<HTMLDialogElement>('confirm');
  $('confirm-text').textContent = text;
  $('confirm-ok').textContent = ok;
  showSheet(dialog);
  return new Promise((resolve) => {
    const done = (value: boolean) => {
      dialog.close();
      $('confirm-ok').removeEventListener('click', yes);
      $('confirm-cancel').removeEventListener('click', no);
      dialog.removeEventListener('cancel', no);
      resolve(value);
    };
    const yes = () => done(true);
    const no = () => done(false);
    $('confirm-ok').addEventListener('click', yes);
    $('confirm-cancel').addEventListener('click', no);
    dialog.addEventListener('cancel', no);
  });
}

export function showStats(rows: [string, string][]) {
  $('stats-list').replaceChildren(...rows.flatMap(([label, value]) =>
    [el('dt', { textContent: label }), el('dd', { textContent: value, dir: 'auto' })]));
  showAttached($<HTMLDialogElement>('stats'));
}

export const showAbout = () => showSheet($<HTMLDialogElement>('about'));

// MARK: - Menus
//
// Menus are plain buttons in a fixed-position list. Keyboard: arrows move (and open submenus or the neighbouring
// menu-bar menu), Home/End, Enter/Space activate, Escape closes one level, Tab closes all, a letter jumps.

export type Command = {
  label: string; icon?: string; logo?: string; hint?: string; shortcut?: string; run?: () => unknown; submenu?: () => MenuItem[];
  gesture?: boolean; actionId?: string;
  checked?: boolean; radio?: boolean; disabled?: boolean; lang?: string;
  /** Drawn in place of the label text, which stays the accessible name (font menus show each font's look). */
  preview?: () => Element | null;
};
export type MenuItem = Command | { separator: true } | { heading: string };
export type MenuSpec = { label: string; items: () => MenuItem[] };

export const SEP: MenuItem = { separator: true };
// Where the pointer was when the last menu opened: a menu appearing under a resting pointer must not react to it
// (keyboard users would see submenus open by themselves).
export const pointer = { x: -1, y: -1 };
export let restingPointer = { x: -1, y: -1 };
document.addEventListener('pointermove', (e) => Object.assign(pointer, { x: e.clientX, y: e.clientY }), true);
export const openMenus: { menu: HTMLElement; anchor: HTMLElement }[] = [];
export let menubarContext: { open: (index: number) => void; index: number; count: number } | null = null;

export function closeMenus(level = 0, focusAnchor = false) {
  let lowest: HTMLElement | undefined;
  while (openMenus.length > level) {
    const { menu, anchor } = openMenus.pop()!;
    menu.remove();
    anchor.setAttribute('aria-expanded', 'false');
    anchor.classList.remove('open');
    lowest = anchor;
  }
  if (level === 0) menubarContext = null;
  if (focusAnchor && lowest) lowest.focus();
}

export function placeMenu(menu: HTMLElement, anchor: HTMLElement, side: boolean, alignEnd: boolean) {
  const r = anchor.getBoundingClientRect();
  const vw = document.documentElement.clientWidth;
  const vh = window.innerHeight;
  const w = menu.offsetWidth;
  const h = menu.offsetHeight;
  let left: number;
  let top: number;
  if (side) {
    const after = rtl() ? r.left - w + 2 : r.right - 2;
    const before = rtl() ? r.right - 2 : r.left - w + 2;
    const fits = (x: number) => x >= 8 && x + w <= vw - 8;
    top = r.top - 6;
    if (fits(after)) left = after;
    else if (fits(before)) left = before;
    else {
      // No room beside the item (phones): open below it, so the item itself stays visible and tappable.
      left = rtl() ? r.right - w - 16 : r.left + 16;
      top = r.bottom + 2;
    }
  } else {
    // A menu from a toolbar button hangs from it on an arrow (menu-bar menus drop straight down, as on the Mac).
    const arrowed = menu.classList.contains('arrowed');
    const gap = arrowed ? 9 : 4;
    left = arrowed ? r.left + r.width / 2 - Math.min(w / 2, 28) : alignEnd !== rtl() ? r.right - w : r.left;
    if (arrowed && (alignEnd !== rtl())) left = r.left + r.width / 2 - w + Math.min(w / 2, 28);
    top = r.bottom + gap;
    menu.dataset.side = 'below';
    if (top + h > vh - 8 && r.top - h - gap > 8) {
      top = r.top - h - gap;
      menu.dataset.side = 'above';
    }
  }
  left = Math.min(Math.max(8, left), vw - w - 8);
  top = Math.max(8, Math.min(top, vh - h - 8));
  menu.style.left = `${Math.max(8, left)}px`;
  menu.style.top = `${top}px`;
  menu.style.setProperty('--arrow-x', `${Math.min(Math.max(14, r.left + r.width / 2 - Math.max(8, left)), w - 14)}px`);
}

export function showMenu(items: MenuItem[], anchor: HTMLElement, level = 0,
  options: { focus?: 'first' | 'last' | false; alignEnd?: boolean; label?: string } = {}) {
  closeMenus(level);
  restingPointer = { ...pointer };
  const menu = el('div', { className: level === 0 && !anchor.classList.contains('menubar-item') && !anchor.closest('.menu') ? 'menu arrowed' : 'menu', role: 'menu' });
  if (options.label) menu.setAttribute('aria-label', options.label);
  menu.style.maxHeight = `${window.innerHeight - 16}px`;
  const entries: { button: HTMLButtonElement; item: Command }[] = [];
  for (const item of items) {
    if ('separator' in item) {
      menu.append(el('div', { className: 'menu-sep', role: 'separator' }));
      continue;
    }
    if ('heading' in item) {
      menu.append(el('div', { className: 'menu-heading', textContent: item.heading, role: 'presentation' }));
      continue;
    }
    const b = el('button', { type: 'button', className: 'menu-item', disabled: !!item.disabled, tabIndex: -1,
      role: item.checked === undefined ? 'menuitem' : item.radio ? 'menuitemradio' : 'menuitemcheckbox' });
    if (item.checked !== undefined) b.setAttribute('aria-checked', String(item.checked));
    if (item.actionId) b.dataset.action = item.actionId;
    const lead = el('span', { className: 'menu-icon' });
    if (item.checked) lead.append(icon('check'));
    else if (item.logo) lead.append(appLogo(item.logo, 18));
    else if (item.icon) lead.append(icon(item.icon));
    const label = el('span', { className: 'menu-label', textContent: item.label });
    if (item.lang) label.lang = item.lang;
    const preview = item.preview?.();
    if (preview) label.replaceChildren(preview, el('span', { className: 'visually-hidden', textContent: item.label }));
    b.append(lead, label);
    if (item.hint) b.append(el('span', { className: 'menu-hint', textContent: item.hint, dir: 'ltr' }));
    if (item.shortcut) b.append(el('span', { className: 'menu-hint', textContent: item.shortcut, dir: 'ltr' }));
    if (item.submenu) {
      b.setAttribute('aria-haspopup', 'menu');
      b.setAttribute('aria-expanded', 'false');
      b.append(el('span', { className: 'menu-chevron' }, icon(rtl() ? 'prev' : 'next')));
    }
    b.addEventListener('click', () => activate(item, b, level));
    b.addEventListener('pointerenter', (e) => {
      if (b.disabled || (e.clientX === restingPointer.x && e.clientY === restingPointer.y)) return;
      b.focus({ preventScroll: true });
      if (item.submenu) {
        if (openMenus[level + 1]?.anchor !== b) showMenu(item.submenu(), b, level + 1, { focus: false });
      } else closeMenus(level + 1);
    });
    entries.push({ button: b, item });
    menu.append(b);
  }
  menu.addEventListener('keydown', (e) => menuKey(e, level, entries));
  document.body.append(menu);
  placeMenu(menu, anchor, level > 0, !!options.alignEnd);
  anchor.setAttribute('aria-expanded', 'true');
  anchor.classList.add('open');
  openMenus.push({ menu, anchor });
  const enabled = entries.filter((e) => !e.item.disabled);
  const checked = enabled.find((e) => e.item.checked);
  if (options.focus) (options.focus === 'last' ? enabled.at(-1) : checked ?? enabled[0])?.button.focus({ preventScroll: true });
  if (checked) checked.button.scrollIntoView({ block: 'nearest' });
}

export function activate(item: Command, b: HTMLButtonElement, level: number) {
  if (item.disabled) return;
  if (item.submenu) {
    showMenu(item.submenu(), b, level + 1, { focus: 'first' });
    return;
  }
  rememberMenuRoot();
  closeMenus(0, true);
  if (item.run) attempt(item.run);
}

export function menuKey(e: KeyboardEvent, level: number, entries: { button: HTMLButtonElement; item: Command }[]) {
  const enabled = entries.filter((x) => !x.item.disabled);
  const index = enabled.findIndex((x) => x.button === document.activeElement);
  const current = enabled[index];
  const forward = rtl() ? 'ArrowLeft' : 'ArrowRight';
  const back = rtl() ? 'ArrowRight' : 'ArrowLeft';
  const focusAt = (i: number) => enabled[(i + enabled.length) % enabled.length]?.button.focus();
  if (e.key === 'ArrowDown') focusAt(index + 1);
  else if (e.key === 'ArrowUp') focusAt(index < 0 ? -1 : index - 1);
  else if (e.key === 'Home') focusAt(0);
  else if (e.key === 'End') focusAt(-1);
  else if (e.key === forward) {
    if (current?.item.submenu) showMenu(current.item.submenu(), current.button, level + 1, { focus: 'first' });
    else if (menubarContext) menubarContext.open(menubarContext.index + 1);
  } else if (e.key === back) {
    if (level > 0) closeMenus(level, true);
    else if (menubarContext) menubarContext.open(menubarContext.index - 1);
  } else if (e.key === 'Escape') closeMenus(level > 0 ? level : 0, true);
  else if (e.key === 'Tab') {
    closeMenus(0, true);
    return;
  } else if (e.key === 'Enter' || e.key === ' ') {
    if (current) activate(current.item, current.button, level);
  } else if (e.key.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey) {
    const key = e.key.toLocaleLowerCase();
    const start = index + 1;
    const order = [...enabled.slice(start), ...enabled.slice(0, start)];
    order.find((x) => x.item.label.toLocaleLowerCase().startsWith(key))?.button.focus();
  } else return;
  e.preventDefault();
  e.stopPropagation();
}

/** A dropdown opened from `anchor` (language menu, ⋮ menus, zoom): toggles, opens with the first item focused. */
export function dropdown(anchor: HTMLElement, items: () => MenuItem[], options: { alignEnd?: boolean; label?: string } = {}) {
  anchor.setAttribute('aria-haspopup', 'menu');
  anchor.setAttribute('aria-expanded', 'false');
  anchor.addEventListener('click', () => {
    if (openMenus[0]?.anchor === anchor) closeMenus(0);
    else showMenu(items(), anchor, 0, { focus: 'first', ...options });
  });
}

/** The menu bar of an editor (role menubar, roving tab stop, hover switches between open menus). */
export function menubar(specs: MenuSpec[]): HTMLElement {
  const bar = el('nav', { className: 'menubar', role: 'menubar', aria: { label: t('editor.menu') } });
  const buttons = specs.map((spec, i) => el('button', { type: 'button', className: 'menubar-item', textContent: spec.label,
    role: 'menuitem', tabIndex: i === 0 ? 0 : -1, aria: { haspopup: 'menu', expanded: 'false' } }));
  const open = (i: number, focus: 'first' | 'last' | false = 'first') => {
    const index = (i + specs.length) % specs.length;
    buttons.forEach((b, n) => (b.tabIndex = n === index ? 0 : -1));
    showMenu(specs[index].items(), buttons[index], 0, { focus, label: specs[index].label });
    menubarContext = { open: (n) => open(n), index, count: specs.length };
  };
  buttons.forEach((b, i) => {
    b.addEventListener('click', () => (openMenus[0]?.anchor === b ? closeMenus(0) : open(i)));
    b.addEventListener('pointerenter', () => {
      if (menubarContext && openMenus.length && openMenus[0].anchor !== b && buttons.includes(openMenus[0].anchor as HTMLButtonElement)) open(i);
    });
    b.addEventListener('keydown', (e) => {
      const forward = rtl() ? 'ArrowLeft' : 'ArrowRight';
      const back = rtl() ? 'ArrowRight' : 'ArrowLeft';
      let next = -1;
      if (e.key === forward) next = (i + 1) % buttons.length;
      else if (e.key === back) next = (i - 1 + buttons.length) % buttons.length;
      else if (e.key === 'ArrowDown' || e.key === 'Enter' || e.key === ' ') open(i, 'first');
      else if (e.key === 'ArrowUp') open(i, 'last');
      else return;
      e.preventDefault();
      if (next >= 0) {
        buttons.forEach((x, n) => (x.tabIndex = n === next ? 0 : -1));
        buttons[next].focus();
      }
    });
  });
  bar.append(...buttons);
  return bar;
}

document.addEventListener('pointerdown', (e) => {
  if (!openMenus.length) return;
  const target = e.target as Node;
  if (openMenus.some(({ menu, anchor }) => menu.contains(target) || anchor.contains(target))) return;
  closeMenus(0);
}, true);
window.addEventListener('resize', () => closeMenus(0));

// MARK: - Popovers (DESIGN.md, "Inspector pattern"): whatever a control opens is attached to that control with an
// arrow and no gap; only whole-document questions (Save As, discarding changes) are sheets under the toolbar.

/** The control that opened what comes next: the menu-bar menu a command was chosen in, or the button last pressed. */
let invoker: HTMLElement | null = null;
const remember = (target: EventTarget | null) => {
  const control = (target as HTMLElement | null)?.closest?.<HTMLElement>('button, [role="button"], select, .status-item');
  if (!control || control.closest('.menu, .attached-popover')) return;
  invoker = control;
};
document.addEventListener('pointerdown', (e) => remember(e.target), true);
document.addEventListener('keydown', (e) => { if (e.key === 'Enter' || e.key === ' ') remember(e.target); }, true);

/** Notes the root of the open menu before a command runs, so its form attaches to the menu's button. */
export function rememberMenuRoot() {
  const root = openMenus[0]?.anchor;
  if (root) invoker = root;
}

/** The visible control to attach a popover to: `preferred`, the remembered invoker, or null (then a sheet). */
export function anchorFor(preferred?: HTMLElement | null): HTMLElement | null {
  for (const candidate of [preferred, invoker]) {
    if (!candidate?.isConnected) continue;
    const r = candidate.getBoundingClientRect();
    if (r.width > 0 && r.height > 0 && r.bottom > 0 && r.top < window.innerHeight) return candidate;
  }
  return null;
}

/** Places `box` (position: fixed) under or above `anchor`, with its arrow pointing at the anchor's centre. */
export function placeAttached(box: HTMLElement, anchor: HTMLElement | null) {
  const vw = document.documentElement.clientWidth;
  const vh = window.innerHeight;
  const w = box.offsetWidth;
  const h = box.offsetHeight;
  if (!anchor) {
    // Nothing to point at: a sheet hanging from the toolbar.
    const bar = document.querySelector<HTMLElement>('.screen:not([hidden]) .editor-bar');
    const top = bar ? bar.getBoundingClientRect().bottom : 56;
    box.style.left = `${Math.max(8, (vw - w) / 2)}px`;
    box.style.top = `${Math.max(8, Math.min(top, vh - h - 8))}px`;
    box.dataset.side = 'none';
    return;
  }
  const r = anchor.getBoundingClientRect();
  const arrow = 9;
  const below = r.bottom + arrow;
  const above = r.top - arrow - h;
  const side = below + h <= vh - 8 || above < 8 ? 'below' : 'above';
  const top = side === 'below' ? Math.min(below, Math.max(8, vh - h - 8)) : above;
  const centre = r.left + r.width / 2;
  const left = Math.min(Math.max(8, centre - w / 2), vw - w - 8);
  box.style.left = `${left}px`;
  box.style.top = `${Math.max(8, top)}px`;
  box.style.setProperty('--arrow-x', `${Math.min(Math.max(16, centre - left), w - 16)}px`);
  box.dataset.side = side;
}

/**
 * Shows a `<dialog>` as a popover attached to the control that opened it (non-modal, arrow, closes on Escape or a
 * click outside, which also fires `cancel`). The dialog keeps its own form and close handling.
 */
export function showAttached(dialog: HTMLDialogElement, anchor?: HTMLElement | null) {
  const target = anchorFor(anchor);
  dialog.classList.add('attached-popover');
  if (!dialog.isConnected) document.body.append(dialog);
  dialog.show();
  placeAttached(dialog, target);
  const reposition = () => dialog.open && placeAttached(dialog, anchorFor(target));
  const observer = new ResizeObserver(reposition);
  observer.observe(dialog);
  const dismiss = () => {
    if (!dialog.open) return;
    if (dialog.dispatchEvent(new Event('cancel', { cancelable: true }))) dialog.close();
  };
  const outside = (e: PointerEvent) => {
    const node = e.target as Node;
    if (dialog.contains(node) || (target && target.contains(node))) return;
    // Menus and colour palettes opened from inside the popover belong to it.
    if ((node as HTMLElement).closest?.('.menu, .kit-palette, .attached-popover')) return;
    dismiss();
  };
  const keys = (e: KeyboardEvent) => {
    if (e.key === 'Escape' && !e.isComposing) {
      e.preventDefault();
      e.stopPropagation();
      dismiss();
    }
  };
  document.addEventListener('pointerdown', outside, true);
  dialog.addEventListener('keydown', keys);
  window.addEventListener('resize', reposition);
  dialog.addEventListener('close', () => {
    observer.disconnect();
    document.removeEventListener('pointerdown', outside, true);
    dialog.removeEventListener('keydown', keys);
    window.removeEventListener('resize', reposition);
    if (target?.isConnected && dialog.contains(document.activeElement)) target.focus({ preventScroll: true });
  }, { once: true });
  const first = dialog.querySelector<HTMLElement>('[autofocus], input:not([type="hidden"]):not(:disabled), select, textarea, button:not(:disabled)');
  first?.focus({ preventScroll: true });
}

/** Shows a `<dialog>` as a sheet under the toolbar (modal: for questions about the whole document). */
export function showSheet(dialog: HTMLDialogElement) {
  dialog.classList.add('sheet');
  if (!dialog.isConnected) document.body.append(dialog);
  dialog.showModal();
  placeAttached(dialog, null);
}
