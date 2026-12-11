import { el } from '../dom';
import { t } from '../i18n';
import { icon } from '../icons';
import { attempt, setupDialog, showAttached } from './ui';

type Command = { label: string; run: () => unknown };

/** Use the same enabled commands, localized paths and handlers as the active editor's menus. */
export function searchCommands(commands: () => Command[], returnFocus: HTMLElement) {
  const title = t('bar.findCommand');
  const input = el('input', { type: 'search', autofocus: true, aria: { label: title }, placeholder: title });
  const close = el('button', { type: 'button', className: 'icon-button', aria: { label: t('files.close') } }, icon('close'));
  const results = el('div', { className: 'command-results' });
  const empty = el('p', { role: 'status', hidden: true, textContent: t('pdf.noMatches') });
  const dialog = el('dialog', { className: 'dialog command-search', aria: { label: title } },
    el('div', { className: 'command-query' }, icon('search'), input, close), results, empty);
  const listed = commands();
  const dismiss = () => {
    dialog.close();
    if (returnFocus.isConnected) returnFocus.focus({ preventScroll: true });
  };
  const filter = () => {
    const words = input.value.trim().toLocaleLowerCase().split(/\s+/);
    const matches = listed.filter(({ label }) => words.every(word => label.toLocaleLowerCase().includes(word)));
    results.replaceChildren(...matches.map(({ label }) => {
      const entry = el('button', { type: 'button', className: 'menu-item', textContent: label });
      entry.onclick = () => {
        dialog.close();
        const current = commands().find(action => action.label === label);
        if (current) attempt(current.run);
      };
      return entry;
    }));
    empty.hidden = matches.length > 0;
    results.scrollTop = 0;
  };
  input.oninput = filter;
  close.onclick = dismiss;
  dialog.addEventListener('cancel', event => { event.preventDefault(); dismiss(); });
  dialog.addEventListener('keydown', event => {
    if (event.isComposing) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      dismiss();
    } else if (event.target === input && event.key === 'Enter') {
      event.preventDefault();
      results.querySelector('button')?.click();
    } else if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      const buttons = [...results.querySelectorAll('button')];
      const at = buttons.indexOf(document.activeElement as HTMLButtonElement);
      const next = event.key === 'ArrowDown' ? buttons[Math.min(at + 1, buttons.length - 1)] : buttons[at - 1] ?? input;
      next?.focus();
      event.preventDefault();
    }
  });
  filter();
  setupDialog(dialog);
  dialog.addEventListener('close', () => dialog.remove(), { once: true });
  document.body.append(dialog);
  showAttached(dialog);
}
