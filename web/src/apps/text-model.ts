// Pure helpers of the DOC42 text views (no DOM): Markdown/HTML blocks cut into drawable runs, source-snapshot
// Undo/Redo, the source diff for Markup view edits, token colouring by line and line/column arithmetic. Positions are
// UTF-16 code units, as JavaScript strings count them. `test/text-files.mjs` runs these in Node.

/** A block of the formatted view (doc42-core `markup::Block`). */
export type MarkupPiece = { kind: 'text' | 'atom' | 'generated'; rendered: [number, number]; source: [number, number]; src?: string };
export type MarkupSpan = { kind: string; href?: string; open: [number, number]; close: [number, number]; content: [number, number] };
export type MarkupCell = { row: number; column: number; header: boolean; rendered: [number, number] };
export type MarkupBlock = {
  style: 'paragraph' | 'heading' | 'code' | 'rule' | 'raw' | 'table';
  level?: number; quote?: number; lists?: { ordered: boolean; number: number }[]; marker?: boolean;
  source: [number, number]; content: [number, number]; text: string;
  pieces: MarkupPiece[]; spans?: MarkupSpan[]; cells?: MarkupCell[];
};
/** The result of a markup command (doc42-core `markup::Change`). */
export type MarkupChange = { from: number; to: number; old: string; text: string; caret: number; first: number; removed: number;
  blocks: MarkupBlock[]; count?: number };
export type SourceEdit = { from: number; to: number; text: string; selection: [number, number] };

/** One drawable run of a block: plain text with its inline formatting, a list marker, a picture or a line break. */
export type Leaf = { start: number; end: number; kind: 'text' | 'marker' | 'image' | 'break'; text: string; marks: string[];
  href?: string; src?: string };

/** The runs of `block.text` between `from` and `to` (a table cell's range, or the whole block). */
export function blockLeaves(block: MarkupBlock, from = 0, to = block.text.length): Leaf[] {
  const cuts = new Set([from, to]);
  const inside = (n: number) => n > from && n < to;
  for (const p of block.pieces) p.rendered.forEach((n) => inside(n) && cuts.add(n));
  for (const s of block.spans ?? []) s.content.forEach((n) => inside(n) && cuts.add(n));
  const points = [...cuts].sort((a, b) => a - b);
  const leaves: Leaf[] = [];
  for (let i = 0; i + 1 < points.length; i++) {
    const [a, b] = [points[i], points[i + 1]];
    if (a >= b) continue;
    const text = block.text.slice(a, b);
    const piece = block.pieces.find((p) => p.rendered[0] <= a && a < p.rendered[1]);
    const spans = (block.spans ?? []).filter((s) => s.content[0] <= a && b <= s.content[1] && s.content[0] < s.content[1]);
    const marks = [...new Set(spans.map((s) => s.kind))].sort();
    const href = spans.find((s) => s.kind === 'link')?.href;
    let kind: Leaf['kind'] = 'text';
    if (piece?.kind === 'generated') kind = 'marker';
    else if (piece?.kind === 'atom' && piece.src !== undefined) kind = 'image';
    else if (text === ' ') kind = 'break';
    const leaf: Leaf = { start: a, end: b, kind, text, marks, ...(href !== undefined ? { href } : {}),
      ...(kind === 'image' ? { src: piece!.src } : {}) };
    const last = leaves.at(-1);
    if (last && kind === 'text' && last.kind === 'text' && last.end === a && last.href === leaf.href
      && last.marks.join() === marks.join()) {
      last.end = b;
      last.text += text;
    } else {
      leaves.push(leaf);
    }
  }
  return leaves;
}

/** Rendered start of every block: block texts are joined with one `\n`. */
export function blockStarts(blocks: MarkupBlock[]): number[] {
  const starts: number[] = [];
  let at = 0;
  for (const b of blocks) {
    starts.push(at);
    at += b.text.length + 1;
  }
  return starts;
}

/** The block holding a rendered position (a block's end belongs to it) and the position inside it. */
export function locate(starts: number[], blocks: MarkupBlock[], pos: number): { index: number; offset: number } | null {
  if (!blocks.length) return null;
  let lo = 0;
  let hi = starts.length - 1;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (starts[mid] <= pos) lo = mid;
    else hi = mid - 1;
  }
  return { index: lo, offset: Math.max(0, Math.min(pos - starts[lo], blocks[lo].text.length)) };
}

/** The source replacement that turns `before` into `after` (one common prefix and suffix), or null when equal. */
export function sourceDiff(before: string, after: string): { from: number; to: number; text: string } | null {
  if (before === after) return null;
  let prefix = 0;
  const max = Math.min(before.length, after.length);
  while (prefix < max && before.charCodeAt(prefix) === after.charCodeAt(prefix)) prefix++;
  let suffix = 0;
  while (suffix < before.length - prefix && suffix < after.length - prefix
    && before.charCodeAt(before.length - 1 - suffix) === after.charCodeAt(after.length - 1 - suffix)) suffix++;
  return { from: prefix, to: before.length - suffix, text: after.slice(prefix, after.length - suffix) };
}

type Step = { from: number; length: number; old: string; id: number };

/**
 * Undo/Redo of a markup session through source snapshots, as on the Mac: undoing a change puts `old` back over the
 * text it inserted; the change that makes is recorded for Redo. Typing in a row (insertions without a paragraph break,
 * each right after the last) is one step.
 */
export class MarkupHistory {
  private undoStack: Step[] = [];
  private redoStack: Step[] = [];
  private typing: Step | null = null;
  private nextId = 1;
  private savedId = 0;

  get canUndo() { return this.undoStack.length > 0; }
  get canRedo() { return this.redoStack.length > 0; }
  /** Changes since the last `markSaved` (or since opening). */
  get dirty() { return (this.undoStack.at(-1)?.id ?? 0) !== this.savedId; }

  private step(change: MarkupChange): Step {
    return { from: change.from, length: change.text.length, old: change.old, id: this.nextId++ };
  }

  /** A change made by the user (not by Undo/Redo). */
  record(change: MarkupChange, typing = false) {
    if (change.old === change.text) return;
    this.redoStack = [];
    const run = this.typing;
    if (typing && change.old === '' && !change.text.includes('\n') && run && run.from + run.length === change.from
      && this.undoStack.at(-1) === run) {
      run.length += change.text.length;
      return;
    }
    const step = this.step(change);
    this.undoStack.push(step);
    this.typing = typing && change.old === '' ? step : null;
  }

  /** The caret moved by itself: the next typing starts a new step. */
  breakTyping() { this.typing = null; }

  markSaved() {
    this.typing = null;
    this.savedId = this.undoStack.at(-1)?.id ?? 0;
  }

  private command(step: Step) {
    return { op: 'source', from: step.from, to: step.from + step.length, text: step.old };
  }

  /** Runs Undo (`redo` false) or Redo through `apply`; false when there is nothing to do or the command failed. */
  async run(redo: boolean, apply: (command: object) => Promise<MarkupChange | null>): Promise<MarkupChange | null> {
    const [from, to] = redo ? [this.redoStack, this.undoStack] : [this.undoStack, this.redoStack];
    const step = from.pop();
    if (!step) return null;
    this.typing = null;
    const change = await apply(this.command(step));
    if (!change) {
      from.push(step);
      return null;
    }
    // The inverse names the same state as the step (the state with that change applied), in both directions, so
    // returning to the saved state by Undo or Redo is clean again.
    to.push({ ...this.step(change), id: step.id });
    return change;
  }
}

/** Shifts colouring tokens (flat `[start, end, kind, ...]`) through an edit; tokens it touches are dropped. */
export function shiftTokens(tokens: number[], from: number, removed: number, inserted: number): number[] {
  const out: number[] = [];
  const delta = inserted - removed;
  for (let i = 0; i + 2 < tokens.length; i += 3) {
    const [s, e, k] = [tokens[i], tokens[i + 1], tokens[i + 2]];
    if (e <= from) out.push(s, e, k);
    else if (s >= from + removed) out.push(s + delta, e + delta, k);
  }
  return out;
}

const ESCAPES: Record<string, string> = { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' };
export const escapeHtml = (s: string) => s.replace(/[&<>"]/g, (c) => ESCAPES[c]);
/** CSS classes of the five token kinds: comment, string, key, number, keyword. */
export const TOKEN_CLASSES = ['tc', 'ts', 'tk', 'tn', 'tw'];

/** HTML of every line of `text`, coloured by `tokens` (sorted, non-overlapping). An empty line is ''. */
export function highlightLines(text: string, tokens: number[]): string[] {
  const lines: string[] = [];
  let t = 0;
  let start = 0;
  for (;;) {
    const nl = text.indexOf('\n', start);
    const end = nl < 0 ? text.length : nl;
    let html = '';
    let at = start;
    while (t + 2 < tokens.length && tokens[t + 1] <= start) t += 3;
    for (let k = t; k + 2 < tokens.length && tokens[k] < end; k += 3) {
      const s = Math.max(tokens[k], at);
      const e = Math.min(tokens[k + 1], end);
      if (e <= s) continue;
      html += escapeHtml(text.slice(at, s)) + `<span class="${TOKEN_CLASSES[tokens[k + 2]] ?? ''}">${escapeHtml(text.slice(s, e))}</span>`;
      at = e;
    }
    html += escapeHtml(text.slice(at, end));
    lines.push(html);
    if (nl < 0) break;
    start = nl + 1;
  }
  return lines;
}

/** 1-based line and column (UTF-16) of a position. */
export function lineColumn(text: string, pos: number): { line: number; column: number } {
  let line = 1;
  let lineStart = 0;
  for (let i = text.indexOf('\n'); i >= 0 && i < pos; i = text.indexOf('\n', i + 1)) {
    line++;
    lineStart = i + 1;
  }
  return { line, column: pos - lineStart + 1 };
}

/** Start of a 1-based line (clamped to the text). */
export function lineStart(text: string, line: number): number {
  let at = 0;
  for (let n = 1; n < line; n++) {
    const nl = text.indexOf('\n', at);
    if (nl < 0) return at;
    at = nl + 1;
  }
  return at;
}

export const lineCount = (text: string) => text.split('\n').length;

/** Every match of `query` in `text` as `[start, end]`. */
export function findAll(text: string, query: string, matchCase: boolean, limit = 10_000): [number, number][] {
  if (!query) return [];
  const pattern = new RegExp(query.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'), matchCase ? 'g' : 'gi');
  const out: [number, number][] = [];
  for (const m of text.matchAll(pattern)) {
    out.push([m.index, m.index + m[0].length]);
    if (out.length >= limit) break;
  }
  return out;
}

/** How a text file is written back (`sourceOpen`): shown in the status bar. */
export type TextMeta = { encoding: string; bom?: boolean; lineEnding?: string };
export function fileDetails(language: string, meta: TextMeta, text = ''): string {
  const encoding = meta.encoding.toUpperCase().replace('WINDOWS', 'Windows');
  const crlf = meta.lineEnding === 'crlf' || text.includes('\r\n');
  return [language, encoding + (meta.bom ? ' BOM' : ''), crlf ? 'CRLF' : 'LF'].join(' · ');
}

/** Extensions DOC42 opens as Markdown/HTML (doc42-core `markup::Kind::from_extension`). */
export const MARKUP_EXTENSIONS = ['md', 'markdown', 'mdown', 'mkd', 'html', 'htm', 'xhtml'];
/** Plain text extensions (opened in the text editor without a language). */
export const TEXT_EXTENSIONS = ['txt', 'log', 'text'];
/** Source and configuration extensions the text editor colours (doc42-core `source::language_for_file_name`). The
 *  engine (`sourceIsSourceFile`) has the last word; this list only lets the file picker and drops route the files. */
export const SOURCE_EXTENSIONS = ['swift', 'c', 'h', 'cc', 'cpp', 'cxx', 'hpp', 'hh', 'hxx', 'ino', 'm', 'mm', 'cs', 'java', 'groovy',
  'gradle', 'kt', 'kts', 'scala', 'sc', 'js', 'mjs', 'cjs', 'jsx', 'ts', 'tsx', 'mts', 'cts', 'go', 'rs', 'dart', 'php', 'py', 'pyw',
  'pyi', 'rb', 'rake', 'gemspec', 'pl', 'pm', 'r', 'sh', 'bash', 'zsh', 'ksh', 'fish', 'command', 'ps1', 'psm1', 'mk', 'yaml', 'yml',
  'toml', 'ini', 'cfg', 'conf', 'properties', 'env', 'editorconfig', 'gitconfig', 'json', 'jsonc', 'geojson', 'webmanifest', 'css',
  'scss', 'less', 'sql', 'lua', 'xml', 'plist', 'svg', 'xsd', 'xsl', 'xslt', 'csproj', 'xib', 'storyboard', 'vue', 'svelte'];

/** Source and configuration files known by their whole name (doc42-core `source::language_for_file_name`). */
const SOURCE_NAMES = ['makefile', 'gnumakefile', 'dockerfile', '.gitignore', '.gitattributes', '.dockerignore', '.npmrc', '.env',
  '.bashrc', '.zshrc', '.profile', '.bash_profile', '.zprofile'];
export function isSourceFileName(name: string): boolean {
  const base = (name.split(/[\\/]/).pop() ?? name).toLowerCase();
  return SOURCE_NAMES.includes(base) || base.startsWith('dockerfile.') || base.startsWith('.env.');
}

export type TextKind = 'markup' | 'text' | 'rich';
/** How DOC42 opens a file of this extension. */
export function textKind(ext: string): TextKind {
  const e = ext.toLowerCase();
  if (MARKUP_EXTENSIONS.includes(e)) return 'markup';
  if (TEXT_EXTENSIONS.includes(e) || SOURCE_EXTENSIONS.includes(e)) return 'text';
  return 'rich';
}

/** How DOC42 opens a file of this name: whole names (`Makefile`, `.env.local`) first, then the extension. */
export function textKindOf(name: string): TextKind {
  if (isSourceFileName(name)) return 'text';
  const dot = name.lastIndexOf('.');
  return textKind(dot > 0 ? name.slice(dot + 1) : '');
}

// MARK: - Pictures in a converted copy

/** The alternative text of a picture's markup: `![alt](src)` or `<img alt="…">`. */
export function pictureAlt(markup: string): string {
  const md = /^!\[((?:\\.|[^\]])*)\]/.exec(markup);
  if (md) return md[1].replace(/\\(.)/g, '$1');
  const html = /\balt\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))/i.exec(markup);
  return html ? (html[1] ?? html[2] ?? html[3] ?? '').replace(/&quot;/g, '"').replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&amp;/g, '&') : '';
}

/**
 * The source of a Markdown/HTML file prepared for conversion to another format (Download as ▸): a web page cannot read
 * pictures next to the file, so each picture becomes the data URL `embedded` gives for its address (pictures inserted in
 * this tab) or, without one, its alternative text. `<img>` tags the parse does not show as pictures (raw HTML in
 * Markdown) become their alternative text too. The open file is not changed.
 */
export function convertibleSource(source: string, blocks: MarkupBlock[], html: boolean, embedded: (src: string) => string | null = () => null): string {
  const pictures = blocks.flatMap((b) => b.pieces.filter((p) => p.kind === 'atom' && p.src !== undefined))
    .sort((a, b) => b.source[0] - a.source[0]);
  let out = source;
  for (const p of pictures) {
    const markup = out.slice(p.source[0], p.source[1]);
    const alt = pictureAlt(markup);
    const data = /^data:image\//i.test(p.src!) ? p.src! : embedded(p.src!);
    const replacement = data
      ? (html ? `<img src="${data}" alt="${escapeHtml(alt)}">` : `![${alt.replace(/[\[\]\\]/g, '\\$&')}](${data})`)
      : (html ? escapeHtml(alt) : alt.replace(/[\\`*_[\]<>]/g, '\\$&'));
    out = out.slice(0, p.source[0]) + replacement + out.slice(p.source[1]);
  }
  return withoutImgTags(out, html, true);
}

/** `<img>` tags replaced by their alternative text; `keepData` leaves pictures given as data URLs. */
export function withoutImgTags(source: string, html: boolean, keepData: boolean): string {
  let out = source.replace(/<img\b[^>]*>/gi, (tag) => {
    if (keepData && /\bsrc\s*=\s*["']?data:image\//i.test(tag)) return tag;
    const alt = pictureAlt(tag);
    return html ? escapeHtml(alt) : alt;
  });
  if (!html && !keepData) out = out.replace(/!\[((?:\\.|[^\]])*)\]\(\s*data:image\/[^)]*\)/g, '$1');
  return out;
}

// MARK: - Undo/Redo of the text editor

export type TextEditKind = 'type' | 'delete' | 'other';
type TextStep = { from: number; old: string; text: string; before: [number, number]; after: [number, number]; kind: TextEditKind };
/** A replacement to make for Undo/Redo: `from..to` becomes `text`, then `select` is selected. */
export type TextUndoEdit = { from: number; to: number; text: string; select: [number, number] };

/**
 * Undo/Redo of the text editor (plain text, source, the Markup view), so its toolbar and menus know what can be undone.
 * Typing in a row is one step, so is a run of Backspace or Delete; an engine edit (Return, Tab, comment), paste or
 * replace is a step of its own. A caret moved by hand ends the run.
 */
export class TextHistory {
  private undoStack: TextStep[] = [];
  private redoStack: TextStep[] = [];
  private open: TextStep | null = null;
  private readonly limit: number;
  constructor(limit = 500) { this.limit = limit; }

  get canUndo() { return this.undoStack.length > 0; }
  get canRedo() { return this.redoStack.length > 0; }

  clear() {
    this.undoStack = [];
    this.redoStack = [];
    this.open = null;
  }

  /** The caret moved: the next typing starts a new step (unless it is where the run left it). */
  caret(from: number, to: number) {
    if (this.open && (this.open.after[0] !== from || this.open.after[1] !== to)) this.open = null;
  }

  breakRun() { this.open = null; }

  /** `from..from + old.length` was replaced by `text`; the selection was `before` and is `after`. */
  record(from: number, old: string, text: string, before: [number, number], after: [number, number], kind: TextEditKind) {
    if (old === text) return;
    this.redoStack = [];
    const run = this.open;
    if (run && kind === run.kind && kind === 'type' && old === '' && !text.includes('\n') && run.from + run.text.length === from) {
      run.text += text;
      run.after = after;
      return;
    }
    if (run && kind === run.kind && kind === 'delete' && text === '' && run.text === '') {
      if (from + old.length === run.from) {
        run.from = from;
        run.old = old + run.old;
        run.after = after;
        return;
      }
      if (from === run.from) {
        run.old += old;
        run.after = after;
        return;
      }
    }
    const step: TextStep = { from, old, text, before, after, kind };
    this.undoStack.push(step);
    if (this.undoStack.length > this.limit) this.undoStack.shift();
    this.open = kind === 'other' || (kind === 'type' && text.includes('\n')) ? null : step;
  }

  undo(): TextUndoEdit | null {
    const step = this.undoStack.pop();
    if (!step) return null;
    this.open = null;
    this.redoStack.push(step);
    return { from: step.from, to: step.from + step.text.length, text: step.old, select: step.before };
  }

  redo(): TextUndoEdit | null {
    const step = this.redoStack.pop();
    if (!step) return null;
    this.open = null;
    this.undoStack.push(step);
    return { from: step.from, to: step.from + step.old.length, text: step.text, select: step.after };
  }
}
