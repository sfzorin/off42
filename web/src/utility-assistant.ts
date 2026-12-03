import { surfaceAssistant, type EditorAction } from './assistant';
import { t } from './i18n';

type ToolKind = 'labels';
type Control = HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement;
export type UtilityField = {
  id: string;
  label: string;
  node: HTMLElement;
  event?: 'input' | 'change';
  hint?: string;
  before?: () => void;
  after?: () => unknown;
};
export type UtilityAction = EditorAction & { pane: string };

function isControl(node: HTMLElement): node is Control {
  return node instanceof HTMLInputElement || node instanceof HTMLTextAreaElement || node instanceof HTMLSelectElement;
}

function choices(node: HTMLElement) {
  if (node instanceof HTMLSelectElement) return [...node.options].map(o => ({value:o.value, label:o.text}));
  return [...node.querySelectorAll<HTMLButtonElement>('button[data-value]')].map(b => ({
    value:b.dataset.value!, label:b.getAttribute('aria-label') || b.textContent || b.title,
  }));
}

function fieldValue(node: HTMLElement) {
  if (node instanceof HTMLInputElement && node.type === 'checkbox') return node.checked;
  const value = isControl(node) ? node.value : node.dataset.value;
  return value && value.length > 1000 ? {preview:value.slice(0,1000),length:value.length} : value;
}

function setField(field: UtilityField, value: string | undefined) {
  if (value === undefined) throw new Error('Supply a value for this control.');
  const node = field.node;
  if (!isControl(node)) {
    const option = [...node.querySelectorAll<HTMLButtonElement>('button[data-value]')].find(b => b.dataset.value === value);
    if (!option) throw new Error('Choose one of the listed options.');
    field.before?.();
    option.click();
  } else {
    if (node instanceof HTMLSelectElement && ![...node.options].some(option => option.value === value)) {
      throw new Error('Choose one of the listed options.');
    }
    if (node instanceof HTMLInputElement && (node.type === 'number' || node.type === 'range')) {
      const probe = node.cloneNode() as HTMLInputElement;
      probe.value = value;
      if (!value.trim() || !Number.isFinite(probe.valueAsNumber) || probe.valueAsNumber !== Number(value) || !probe.validity.valid) {
        throw new Error('Enter a number within the limits for this control.');
      }
    }
    if (node instanceof HTMLInputElement && node.type === 'checkbox' && value !== 'true' && value !== 'false') {
      throw new Error('Use true or false.');
    }
    field.before?.();
    if (node instanceof HTMLInputElement && node.type === 'checkbox') node.checked = value === 'true';
    else node.value = value;
    node.dispatchEvent(new Event(field.event ?? 'input', {bubbles:true}));
  }
  return field.after?.();
}

/** Bind each tool's actual controls and export functions to its file assistant. */
export function mountUtilityAssistant(kind: ToolKind, fields: () => UtilityField[], commands: () => UtilityAction[], state: () => unknown,
  root = document.getElementById(kind)!) {
  const tabs = [...root.querySelectorAll<HTMLButtonElement>('[role=tab][data-pane]')];
  const show = (pane: string) => {
    // Tools without tabs (LBL42) name no pane.
    if (!pane && !tabs.length) return;
    const tab = tabs.find(tab => tab.dataset.pane === pane);
    if (!tab) throw new Error('Choose one of the listed tabs.');
    if (tab.getAttribute('aria-selected') !== 'true') tab.click();
  };
  const fieldAction = (field: UtilityField): EditorAction => {
    const node = field.node;
    const options = choices(node);
    let value = field.hint || 'text';
    if (options.length) value = options.length > 30 ? options.map(option=>option.value).join(' | ') : JSON.stringify(options);
    else if (node instanceof HTMLInputElement && node.type === 'checkbox') value = 'true | false';
    else if (node instanceof HTMLInputElement && (node.type === 'range' || node.type === 'number')) {
      value = ['number', node.min && 'min '+node.min, node.max && 'max '+node.max, node.step && 'step '+node.step].filter(Boolean).join(', ');
    }
    return {id:'set_'+field.id, label:field.label, value, run:value => {
      const pane = node.closest<HTMLElement>('.pane')?.dataset.pane;
      if (pane) show(pane);
      return setField(field, value);
    }};
  };
  const panel = surfaceAssistant({
    kind,
    snapshot: () => ({
      tab: tabs.find(tab => tab.getAttribute('aria-selected') === 'true')?.dataset.pane,
      tabs: tabs.map(tab => ({id:tab.dataset.pane, name:tab.textContent})),
      settings: Object.fromEntries(fields().map(field => [field.id, fieldValue(field.node)])),
      details: state(),
    }),
    actions: () => [
      ...(tabs.length ? [{id:'select_tab', label:t('bar.menu'), value:tabs.map(tab => tab.dataset.pane).join(' | '), run:(value?: string)=>show(value ?? '')}] : []),
      ...fields().map(fieldAction),
      ...commands().map(({pane, run, ...action}) => ({...action, run:(value?: string) => { show(pane); return run(value); }})),
    ],
  });
  root.append(panel.element);
}
