// The DOC42 text editor (plain text, source code and the Markup view of Markdown/HTML), as `CodeEditor.swift` on the
// Mac: monospaced text with a line-number gutter, the caret line tinted, colouring by language from the engine's
// tokens, Return/Tab/Shift-Tab/Toggle Comment through the engine's editing helpers, Wrap Lines and a text size.
//
// The text is a <textarea> (native caret, selection, input methods, spelling off) whose glyphs are transparent over a
// layer that draws the same text coloured, one element per line; the line numbers are that layer's counters, so
// wrapped lines keep their numbers aligned. Undo/Redo are the editor's own (`TextHistory`): every change of the text is
// recorded as a replacement, so the toolbar knows what can be undone; the browser's Undo is not used.
import { el } from '../dom';
import { call } from '../engine';
import { type SourceEdit, type TextEditKind, TextHistory, highlightLines, lineColumn, lineStart, shiftTokens, sourceDiff } from './text-model';

export type CodeEditorOptions = {
  text: string; language: string; indentUnit: string; label: string;
  /** The text changed (typing, an edit command, Undo/Redo). */
  onChange?: () => void;
  /** The caret or selection moved. */
  onCaret?: () => void;
  /** Keys the editor does not handle (Find, Go to Line are offered to the host first). */
  onKey?: (e: KeyboardEvent) => boolean;
};

const WRAP_KEY = 'off42.doc.text.wrap';
export const wrapPreference = (): boolean => {
  try { return localStorage.getItem(WRAP_KEY) !== '0'; } catch { return true; }
};
const storeWrap = (on: boolean) => {
  try { localStorage.setItem(WRAP_KEY, on ? '1' : '0'); } catch { /* storage unavailable */ }
};
const isMod = (e: KeyboardEvent) => (/Mac|iPhone|iPad/.test(navigator.platform) ? e.metaKey : e.ctrlKey) && !e.altKey;

export class CodeEditor {
  readonly element: HTMLElement;
  readonly textarea: HTMLTextAreaElement;
  private readonly lines: HTMLElement;
  private readonly scroller: HTMLElement;
  private rendered: string[] = [];
  private tokens: number[] = [];
  private shown = '';
  private tokenTimer = 0;
  private tokenRequest = 0;
  private currentLine = -1;
  /** Engine edits (Return, Tab…) run one after another; input that arrives meanwhile waits for them. */
  private chain: Promise<unknown> = Promise.resolve();
  private busy = 0;
  private tabMovesFocus = false;
  /** Undo/Redo, and the text and selection as last recorded in it. */
  readonly history = new TextHistory();
  private recorded = '';
  private selectionBefore: [number, number] = [0, 0];
  private inputKind: TextEditKind = 'other';
  wrap = wrapPreference();
  language: string;
  indentUnit: string;

  constructor(private readonly options: CodeEditorOptions) {
    this.language = options.language;
    this.indentUnit = options.indentUnit;
    this.textarea = el('textarea', { className: 'code-input', spellcheck: false, aria: { label: options.label, multiline: 'true' } });
    this.textarea.setAttribute('autocapitalize', 'off');
    this.textarea.setAttribute('autocomplete', 'off');
    this.textarea.setAttribute('autocorrect', 'off');
    this.textarea.dir = 'ltr';
    this.lines = el('div', { className: 'code-lines', aria: { hidden: 'true' } });
    const layer = el('div', { className: 'code-layer' }, this.lines, this.textarea);
    this.scroller = el('div', { className: 'code-scroll' }, layer);
    this.element = el('div', { className: 'code-editor', dir: 'ltr' }, this.scroller);
    this.textarea.value = options.text;
    this.shown = options.text;
    this.recorded = options.text;
    this.setWrap(this.wrap, false);
    this.render();
    this.requestTokens(0);

    const ta = this.textarea;
    ta.addEventListener('input', (e) => this.changed((e as InputEvent).isComposing));
    // A composition is recorded once, when it ends.
    ta.addEventListener('compositionstart', () => { this.selectionBefore = [ta.selectionStart, ta.selectionEnd]; });
    ta.addEventListener('compositionend', () => {
      this.inputKind = 'type';
      this.record();
    });
    // The textarea is as tall and wide as its text; it must never scroll inside itself.
    ta.addEventListener('scroll', () => { ta.scrollTop = 0; ta.scrollLeft = 0; });
    for (const type of ['keyup', 'mouseup', 'focus', 'select', 'selectionchange']) ta.addEventListener(type, () => this.caretMoved());
    ta.addEventListener('beforeinput', (e) => {
      if (e.inputType === 'historyUndo' || e.inputType === 'historyRedo') {
        e.preventDefault();
        void (e.inputType === 'historyUndo' ? this.undo() : this.redo());
        return;
      }
      if (e.isComposing) return;
      if (!this.busy) {
        this.selectionBefore = [ta.selectionStart, ta.selectionEnd];
        this.inputKind = e.inputType === 'insertText' ? 'type' : /^delete(Content|Word)(Backward|Forward)$/.test(e.inputType) ? 'delete' : 'other';
        return;
      }
      // Typing during an engine edit waits for it, so it lands after the edit's text.
      e.preventDefault();
      const type = e.inputType;
      const data = e.data ?? e.dataTransfer?.getData('text/plain') ?? '';
      this.queue(async () => {
        if (type.startsWith('insert') && data) this.insert(data, type === 'insertText' ? 'type' : 'other');
        else if (type === 'deleteContentBackward' || type === 'deleteContentForward') {
          const { from, to } = this.selection();
          const [a, b] = from !== to ? [from, to] : type === 'deleteContentBackward' ? [Math.max(0, from - 1), from] : [from, Math.min(this.value.length, from + 1)];
          if (a < b) this.replace(a, b, '', [a, a], 'delete');
        }
      });
    });
    ta.addEventListener('keydown', (e) => this.keydown(e));
  }

  get value() { return this.textarea.value; }

  /** Replaces the whole text (a new file or a switch of view): Undo history starts again. */
  setValue(text: string) {
    this.textarea.value = text;
    this.recorded = text;
    this.history.clear();
    this.textarea.setSelectionRange(0, 0);
    this.tokens = [];
    this.render();
    this.requestTokens(0);
    this.caretMoved();
  }

  setLanguage(language: string, indentUnit = this.indentUnit) {
    this.language = language;
    this.indentUnit = indentUnit;
    this.tokens = [];
    this.render();
    this.requestTokens(0);
  }

  setWrap(on: boolean, remember = true) {
    this.wrap = on;
    this.element.classList.toggle('wrap', on);
    this.textarea.wrap = on ? 'soft' : 'off';
    if (remember) storeWrap(on);
  }

  /** Text size from the zoom (100 % = 13 px). */
  setZoom(percent: number) {
    this.element.style.setProperty('--code-size', `${(13 * percent) / 100}px`);
  }

  focus() { this.textarea.focus({ preventScroll: true }); }

  /** The selection, start ≤ end, and where the caret is. */
  selection() {
    const ta = this.textarea;
    const caret = ta.selectionDirection === 'backward' ? ta.selectionStart : ta.selectionEnd;
    return { from: ta.selectionStart, to: ta.selectionEnd, caret };
  }

  /** "Line n, Column n" data for the status bar. */
  position() {
    const { from, to, caret } = this.selection();
    return { ...lineColumn(this.value, caret), selected: to - from };
  }

  select(from: number, to = from, scroll = true) {
    this.textarea.setSelectionRange(from, to);
    this.caretMoved();
    if (scroll) this.reveal(to);
  }

  goToLine(line: number) {
    const at = lineStart(this.value, line);
    this.focus();
    this.select(at, at);
  }

  /** Replaces `from..to` with `text` as one Undo step (`kind` lets typing and deleting runs continue) and selects
   *  `selection` (new coordinates). */
  replace(from: number, to: number, text: string, selection?: [number, number], kind: TextEditKind = 'other') {
    const ta = this.textarea;
    this.focus();
    this.selectionBefore = [ta.selectionStart, ta.selectionEnd];
    this.inputKind = kind;
    ta.setRangeText(text, from, to, 'end');
    const [a, b] = selection ?? [from + text.length, from + text.length];
    ta.setSelectionRange(a, b);
    this.changed(false);
    this.select(a, b);
  }

  get canUndo() { return this.history.canUndo; }
  get canRedo() { return this.history.canRedo; }

  /** Undo or Redo one step (after any engine edit still on its way). */
  undo() { return this.queue(async () => this.step(this.history.undo())); }
  redo() { return this.queue(async () => this.step(this.history.redo())); }

  private step(edit: ReturnType<TextHistory['undo']>) {
    if (!edit) return;
    const ta = this.textarea;
    this.focus();
    ta.setRangeText(edit.text, edit.from, edit.to, 'end');
    this.recorded = ta.value;
    ta.setSelectionRange(edit.select[0], edit.select[1]);
    this.changed(false);
    this.select(edit.select[0], edit.select[1]);
  }

  /** Records the change since the last record as one replacement. */
  private record() {
    const text = this.value;
    const previous = this.recorded;
    const diff = sourceDiff(previous, text);
    this.recorded = text;
    if (!diff) return;
    const ta = this.textarea;
    this.history.record(diff.from, previous.slice(diff.from, diff.to), diff.text, this.selectionBefore,
      [ta.selectionStart, ta.selectionEnd], this.inputKind);
    this.inputKind = 'other';
  }

  /** Inserts text at the selection (one Undo step). */
  insert(text: string, kind: TextEditKind = 'other') {
    const { from, to } = this.selection();
    this.replace(from, to, text, undefined, kind);
  }

  /** Applies an editing helper's result (`sourceNewline`, `sourceTab`…). */
  private applyEdit(edit: SourceEdit | null) {
    if (!edit) return;
    const current = this.value.slice(edit.from, edit.to);
    if (current === edit.text) return this.select(edit.selection[0], edit.selection[1]);
    // Keep the unchanged ends out of the replacement, so Undo restores exactly what changed.
    const diff = sourceDiff(current, edit.text);
    if (!diff) return;
    this.replace(edit.from + diff.from, edit.from + diff.to, diff.text, edit.selection);
  }

  private queue(task: () => Promise<unknown>) {
    this.busy++;
    const next = this.chain.then(task, task).finally(() => { this.busy--; });
    this.chain = next.catch(() => undefined);
    return next;
  }

  /** Runs an engine helper on the current text and selection, then applies its edit. */
  run(name: 'sourceNewline' | 'sourceTab' | 'sourceShiftRight' | 'sourceShiftLeft' | 'sourceComment') {
    return this.queue(async () => {
      const text = this.value;
      const { from, to } = this.selection();
      let result: string;
      if (name === 'sourceNewline') result = await call<string>('sourceNewline', text, from, to, this.language, this.indentUnit);
      else if (name === 'sourceTab') result = await call<string>('sourceTab', text, from, to, this.indentUnit);
      else if (name === 'sourceComment') result = await call<string>('sourceComment', text, from, to, this.language);
      else result = await call<string>('sourceShift', text, from, to, name === 'sourceShiftRight', this.indentUnit);
      // The text cannot change meanwhile (input waits for the queue), but a view switch may have replaced it.
      if (this.value !== text) return;
      this.applyEdit(JSON.parse(result) as SourceEdit | null);
    });
  }

  /** Waits for queued engine edits. */
  settle() { return this.chain; }
  get pending() { return this.busy > 0; }

  private keydown(e: KeyboardEvent) {
    if (e.isComposing || e.keyCode === 229) return;
    if (this.options.onKey?.(e)) return;
    const mod = isMod(e);
    const key = e.key.toLowerCase();
    if (mod && (key === 'z' || (key === 'y' && !/Mac|iPhone|iPad/.test(navigator.platform)))) {
      e.preventDefault();
      void (key === 'y' || e.shiftKey ? this.redo() : this.undo());
      return;
    }
    if (e.key === 'Escape') {
      this.tabMovesFocus = true;
      return;
    }
    if (e.key === 'Tab' && !mod && !e.altKey && !e.ctrlKey && !e.metaKey) {
      // After Escape, Tab leaves the editor (keyboard users are never trapped).
      if (this.tabMovesFocus) {
        this.tabMovesFocus = false;
        return;
      }
      e.preventDefault();
      void this.run(e.shiftKey ? 'sourceShiftLeft' : 'sourceTab');
      return;
    }
    this.tabMovesFocus = false;
    if (e.key === 'Enter' && !mod && !e.shiftKey && !e.altKey && !e.ctrlKey && !e.metaKey) {
      e.preventDefault();
      void this.run('sourceNewline');
    } else if (mod && (e.key === '/' || e.code === 'Slash')) {
      e.preventDefault();
      void this.run('sourceComment');
    } else if (mod && (e.key === ']' || e.key === '[')) {
      e.preventDefault();
      void this.run(e.key === ']' ? 'sourceShiftRight' : 'sourceShiftLeft');
    }
  }

  private changed(composing: boolean) {
    if (!composing) this.record();
    const text = this.value;
    const diff = sourceDiff(this.shown, text);
    if (diff) this.tokens = shiftTokens(this.tokens, diff.from, diff.to - diff.from, diff.text.length);
    this.render();
    this.requestTokens(text.length > 200_000 ? 250 : 60);
    this.caretMoved();
    this.options.onChange?.();
  }

  private requestTokens(delay: number) {
    clearTimeout(this.tokenTimer);
    const request = ++this.tokenRequest;
    this.tokenTimer = window.setTimeout(async () => {
      const text = this.value;
      if (this.language === 'text' || text.length > 4_000_000) {
        if (this.tokens.length) {
          this.tokens = [];
          this.render();
        }
        return;
      }
      try {
        const tokens = JSON.parse(await call<string>('sourceTokens', text, this.language)) as number[];
        if (request !== this.tokenRequest || this.value !== text) return;
        this.tokens = tokens;
        this.render();
      } catch {
        // Colouring is optional: the text stays readable without it.
      }
    }, delay);
  }

  /** Draws the coloured lines; only lines whose HTML changed are replaced. */
  private render() {
    const text = this.value;
    this.shown = text;
    const html = highlightLines(text, this.tokens);
    const children = this.lines.children;
    if (html.length !== this.rendered.length) {
      this.lines.innerHTML = html.map((h) => `<div class="code-line">${h || '<br>'}</div>`).join('');
      this.currentLine = -1;
    } else {
      html.forEach((h, i) => {
        if (h !== this.rendered[i]) children[i].innerHTML = h || '<br>';
      });
    }
    this.rendered = html;
    this.markLine();
  }

  private markLine() {
    const line = lineColumn(this.value, this.selection().caret).line - 1;
    if (line === this.currentLine) return;
    this.lines.children[this.currentLine]?.classList.remove('current');
    this.lines.children[line]?.classList.add('current');
    this.currentLine = line;
  }

  private caretMoved() {
    this.history.caret(this.textarea.selectionStart, this.textarea.selectionEnd);
    this.markLine();
    this.options.onCaret?.();
  }

  /** Scrolls the line holding `pos` into view. */
  reveal(pos: number) {
    const line = this.lines.children[lineColumn(this.value, pos).line - 1] as HTMLElement | undefined;
    if (!line) return;
    const top = line.offsetTop;
    const view = this.scroller;
    if (top < view.scrollTop) view.scrollTop = top - 8;
    else if (top + line.offsetHeight > view.scrollTop + view.clientHeight) view.scrollTop = top + line.offsetHeight - view.clientHeight + 8;
  }

  dispose() {
    clearTimeout(this.tokenTimer);
    this.tokenRequest++;
  }
}
