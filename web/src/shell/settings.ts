// Settings (DESIGN.md, "Web: settings"): the theme (as the system, light or dark) and the interface language. They
// open as a popover from the start window's gear and from View ▸ Appearance; the start window no longer carries a
// language picker. Documents, slides and labels stay on white paper in both themes.
import { el } from '../dom';
import { LANGUAGES, language, switchLanguage, t } from '../i18n';
import { segmented } from './kit';
import { showAbout, showAttached } from './ui';

export type Theme = 'system' | 'light' | 'dark';
const KEY = 'off42.theme';
const originals = new WeakMap<CSSMediaRule, string>();
const DARK = /\(\s*prefers-color-scheme\s*:\s*dark\s*\)/g;

export function theme(): Theme {
  try {
    const value = localStorage.getItem(KEY);
    return value === 'light' || value === 'dark' ? value : 'system';
  } catch {
    return 'system';
  }
}

/** Rewrites the style sheets' dark-scheme media rules so they follow the chosen theme rather than the system. */
export function applyTheme(choice: Theme = theme()) {
  const visit = (rules: CSSRuleList) => {
    for (const rule of rules) {
      if (rule instanceof CSSMediaRule) {
        const original = originals.get(rule) ?? rule.media.mediaText;
        if (DARK.test(original)) {
          DARK.lastIndex = 0;
          originals.set(rule, original);
          rule.media.mediaText = choice === 'system' ? original
            : original.replace(DARK, choice === 'dark' ? '(min-width: 0px)' : '(max-width: 0px)');
        }
        DARK.lastIndex = 0;
        visit(rule.cssRules);
      }
    }
  };
  for (const sheet of document.styleSheets) {
    try {
      visit(sheet.cssRules);
    } catch {
      // A sheet from another origin (none in this app) cannot be read.
    }
  }
  const root = document.documentElement;
  root.style.colorScheme = choice === 'system' ? '' : choice;
  root.dataset.theme = choice;
  const dark = choice === 'dark' || (choice === 'system' && matchMedia('(prefers-color-scheme: dark)').matches);
  document.querySelectorAll<HTMLMetaElement>('meta[name="theme-color"]').forEach((meta) => {
    meta.content = dark ? '#262628' : '#f6f6f7';
    if (choice !== 'system') meta.removeAttribute('media');
  });
}

export function setTheme(choice: Theme) {
  try {
    localStorage.setItem(KEY, choice);
  } catch {
    // Storage unavailable: the theme lasts for this tab.
  }
  applyTheme(choice);
}

/** The settings popover: theme, language and About, attached to `anchor`. */
export function showSettings(anchor: HTMLElement) {
  const title = t('settings.title');
  const themes = segmented<Theme>({ value: theme(), label: t('settings.theme'), items: [
    { value: 'system', label: t('settings.themeSystem') },
    { value: 'light', label: t('settings.themeLight') },
    { value: 'dark', label: t('settings.themeDark') },
  ], onChange: setTheme });
  const languages = el('select', { className: 'settings-language', aria: { label: t('app.language') } },
    ...LANGUAGES.map(([code, name]) => el('option', { value: code, textContent: name, lang: code, selected: code === language })));
  languages.addEventListener('change', () => switchLanguage(languages.value));
  const about = el('button', { type: 'button', className: 'text-button settings-about', textContent: t('app.site') });
  const dialog = el('dialog', { className: 'settings-popover', aria: { label: title } },
    el('h2', { textContent: title }),
    el('div', { className: 'settings-row' }, el('span', { textContent: t('settings.theme') }), themes),
    el('label', { className: 'settings-row' }, el('span', { textContent: t('app.language') }), languages),
    el('p', { className: 'settings-note', textContent: t('settings.languageNote') }),
    el('div', { className: 'settings-actions' }, about));
  about.addEventListener('click', () => { dialog.close(); showAbout(); });
  dialog.addEventListener('close', () => dialog.remove(), { once: true });
  showAttached(dialog, anchor);
}
