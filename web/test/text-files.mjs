// DOC42 text files in the web app, without a browser: the engine's Markdown/HTML sessions and text-file exports
// (off42-wasm) and the page's pure helpers (src/apps/text-model.ts) that drive the formatted view, Undo/Redo, the
// Markup view and the text editor. Run after `npm run build:wasm`; part of `npm test`.
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import assert from 'node:assert/strict';
import * as off42 from '../src/wasm/off42_wasm.js';
import { MarkupHistory, blockLeaves, blockStarts, findAll, highlightLines, lineColumn, lineStart, locate, shiftTokens, sourceDiff,
  textKind, fileDetails, TextHistory, isSourceFileName, textKindOf, convertibleSource, withoutImgTags, pictureAlt } from '../src/apps/text-model.ts';

const here = dirname(fileURLToPath(import.meta.url));
off42.initSync({ module: readFileSync(join(here, '..', 'src', 'wasm', 'off42_wasm_bg.wasm')) });

const encode = (s) => new TextEncoder().encode(s);
const decode = (b) => new TextDecoder().decode(b);
const apply = (id, command) => JSON.parse(off42.markupApply(id, JSON.stringify(command)));
const blocks = (id) => JSON.parse(off42.markupBlocks(id));

let passed = 0;
async function check(name, fn) {
  try {
    await fn();
    passed += 1;
    console.log(`ok   ${name}`);
  } catch (error) {
    console.error(`FAIL ${name}\n${error?.stack ?? error}`);
    process.exit(1);
  }
}

/** The page's model of a session: blocks kept in step from each Change, as text-documents.ts does. */
function mirror(id) {
  const state = { blocks: blocks(id) };
  state.apply = (command, typing = false, history) => {
    const change = apply(id, command);
    state.blocks.splice(change.first, change.removed, ...change.blocks);
    history?.record(change, typing);
    return change;
  };
  state.text = () => state.blocks.map((b) => b.text).join('\n');
  return state;
}

const MD = '# Title\n\nSome **bold** and [link](https://example.com) text.\n\n- one\n- two\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n![pic](img.png)\n';

await check('routing: Markdown/HTML are markup, txt/log and source files are text, Word files stay rich', () => {
  for (const ext of ['md', 'markdown', 'html', 'htm', 'xhtml']) assert.equal(textKind(ext), 'markup', ext);
  for (const ext of ['txt', 'log', 'text', 'json', 'py', 'rs', 'swift', 'yaml', 'xml', 'sh']) assert.equal(textKind(ext), 'text', ext);
  for (const ext of ['docx', 'odt', 'rtf']) assert.equal(textKind(ext), 'rich', ext);
  assert.equal(off42.sourceIsSourceFile('a.py'), true);
  assert.equal(off42.sourceIsSourceFile('a.md'), false);
  assert.equal(off42.sourceIsSourceFile('notes.txt'), false);
});

await check('routing by name: Makefile, Dockerfile, dot files and .env open in the text editor', () => {
  const names = ['Makefile', 'makefile', 'GNUmakefile', 'Dockerfile', 'Dockerfile.dev', '.gitignore', '.gitattributes', '.dockerignore',
    '.npmrc', '.env', '.env.local', '.bashrc', '.zshrc', '.profile'];
  for (const name of names) {
    assert.equal(isSourceFileName(name), true, name);
    assert.equal(off42.sourceIsSourceFile(name), true, `engine: ${name}`);
    assert.equal(textKindOf(name), 'text', name);
  }
  assert.equal(off42.sourceDetect('Makefile', 'all:\n\techo\n'), 'makefile');
  assert.equal(off42.sourceDetect('Dockerfile.dev', 'FROM x\n'), 'dockerfile');
  for (const name of ['notes', 'report.docx', 'README.md', 'Makefile.docx', 'env']) assert.equal(isSourceFileName(name), false, name);
  assert.equal(textKindOf('README.md'), 'markup');
  assert.equal(textKindOf('report.docx'), 'rich');
  assert.equal(textKindOf('a.txt'), 'text');
});

await check('an unedited Markdown file with a BOM and CRLF saves byte for byte', () => {
  const bytes = new Uint8Array([0xef, 0xbb, 0xbf, ...encode('# Héllo\r\n\r\nText *here*.\r\n')]);
  const id = off42.markupOpen(bytes, 'md');
  assert.deepEqual([...off42.markupSave(id)], [...bytes]);
  const info = JSON.parse(off42.markupInfo(id));
  assert.equal(info.kind, 'markdown');
  assert.equal(info.bom, true);
  off42.markupClose(id);
});

await check('blocks become runs: list markers, bold, links, pictures and table cells', () => {
  const id = off42.markupOpen(encode(MD), 'md');
  const all = blocks(id);
  const paragraph = blockLeaves(all[1]);
  assert.deepEqual(paragraph.map((l) => [l.text, l.marks.join()]), [['Some ', ''], ['bold', 'strong'], [' and ', ''], ['link', 'link'], [' text.', '']]);
  assert.equal(paragraph[3].href, 'https://example.com');
  const item = blockLeaves(all[2]);
  assert.equal(item[0].kind, 'marker');
  assert.equal(item[0].text.trim(), '•');
  assert.equal(item[1].text, 'one');
  const table = all.find((b) => b.style === 'table');
  assert.deepEqual(table.cells.map((c) => blockLeaves(table, c.rendered[0], c.rendered[1]).map((l) => l.text).join('')), ['a', 'b', '1', '2']);
  assert.ok(table.cells[0].header);
  const picture = blockLeaves(all.at(-1));
  assert.equal(picture[0].kind, 'image');
  assert.equal(picture[0].src, 'img.png');
  // Every run covers exactly its rendered text: positions map one for one.
  for (const b of all) for (const l of blockLeaves(b)) assert.equal(b.text.slice(l.start, l.end), l.text);
  off42.markupClose(id);
});

await check('typing, Enter and Backspace in the formatted view edit the source; changes keep the page model in step', () => {
  const id = off42.markupOpen(encode(MD), 'md');
  const page = mirror(id);
  const starts = blockStarts(page.blocks);
  const end = starts[1] + page.blocks[1].text.length;
  page.apply({ op: 'replace', from: end, to: end, text: '!' }, true);
  assert.match(off42.markupSource(id), /text\.!\n/);
  page.apply({ op: 'replace', from: end + 1, to: end + 1, text: '\n' });
  page.apply({ op: 'replace', from: end + 2, to: end + 2, text: 'New' }, true);
  assert.match(off42.markupSource(id), /text\.!\n\nNew\n/);
  assert.equal(page.text(), off42.markupText(id));
  const c = page.apply({ op: 'replace', from: end + 1, to: end + 2, text: '' });
  assert.equal(c.caret, end + 1);
  assert.equal(page.text(), off42.markupText(id));
  off42.markupClose(id);
});

await check('typing a space and words at the end of a paragraph keeps the spaces (Hello + " ab cd")', () => {
  const id = off42.markupOpen(encode('Hello\n'), 'md');
  const page = mirror(id);
  let at = page.text().length;
  for (const ch of ' ab cd') {
    page.apply({ op: 'replace', from: at, to: at, text: ch }, true);
    at += 1;
    assert.equal(page.text(), off42.markupText(id));
  }
  assert.equal(off42.markupSource(id), 'Hello ab cd\n');
  assert.equal(off42.markupText(id), 'Hello ab cd');
  assert.equal(decode(off42.markupSave(id)), 'Hello ab cd\n');
  off42.markupClose(id);
});

await check('Undo/Redo through source snapshots: typing in a row is one step, saved state is clean again', () => {
  const id = off42.markupOpen(encode('Hello world\n'), 'md');
  const page = mirror(id);
  const history = new MarkupHistory();
  const original = off42.markupSource(id);
  for (const [i, ch] of [...'abc'].entries()) page.apply({ op: 'replace', from: 5 + i, to: 5 + i, text: ch }, true, history);
  assert.equal(off42.markupSource(id), 'Helloabc world\n');
  page.apply({ op: 'toggle', span: 'strong', from: 0, to: 5 }, false, history);
  assert.equal(off42.markupSource(id), '**Hello**abc world\n');
  assert.ok(history.dirty);
  const run = (redo) => history.run(redo, async (command) => page.apply(command));
  return (async () => {
    await run(false);
    assert.equal(off42.markupSource(id), 'Helloabc world\n');
    await run(false);
    assert.equal(off42.markupSource(id), original, 'typing in a row undoes as one step');
    assert.equal(history.dirty, false);
    assert.equal(history.canUndo, false);
    await run(true);
    await run(true);
    assert.equal(off42.markupSource(id), '**Hello**abc world\n');
    history.markSaved();
    assert.equal(history.dirty, false);
    await run(false);
    assert.equal(history.dirty, true);
    await run(true);
    assert.equal(history.dirty, false);
    assert.equal(page.text(), off42.markupText(id));
    off42.markupClose(id);
  })();
});

await check('styles, lists, links, pictures, tables and Replace All are markup commands', () => {
  const id = off42.markupOpen(encode('First line\n\nSecond line\n'), 'md');
  apply(id, { op: 'style', style: 'heading', level: 2, from: 0, to: 0 });
  assert.match(off42.markupSource(id), /^## First line/);
  const starts = blockStarts(blocks(id));
  apply(id, { op: 'list', ordered: true, from: starts[1], to: starts[1] });
  assert.match(off42.markupSource(id), /1\. Second line/);
  apply(id, { op: 'link', from: 6, to: 10, href: 'https://off42.cc' });
  assert.match(off42.markupSource(id), /\[line\]\(https:\/\/off42\.cc\)/);
  apply(id, { op: 'link', from: 6, to: 10, href: '' });
  assert.doesNotMatch(off42.markupSource(id), /\]\(/);
  apply(id, { op: 'image', at: 0, src: 'photo%20one.png', alt: 'photo one' });
  assert.match(off42.markupSource(id), /!\[photo one\]\(photo%20one\.png\)/);
  apply(id, { op: 'table', at: 0, rows: 2, columns: 2 });
  assert.ok(blocks(id).some((b) => b.style === 'table'));
  const replaced = apply(id, { op: 'replaceAll', find: 'line', with: 'row', matchCase: false });
  assert.equal(replaced.count, 2);
  assert.throws(() => apply(id, { op: 'toggle', span: 'underline', from: 0, to: 3 }), /not available/);
  off42.markupClose(id);
});

await check('HTML keeps its tags; underline is HTML only', () => {
  const html = '<!doctype html>\n<html><body>\n<p>Hello <b>bold</b> world</p>\n</body></html>\n';
  const id = off42.markupOpen(encode(html), 'html');
  assert.equal(decode(off42.markupSave(id)), html);
  const text = off42.markupText(id);
  const at = text.indexOf('world');
  apply(id, { op: 'toggle', span: 'underline', from: at, to: at + 5 });
  assert.match(off42.markupSource(id), /<u>world<\/u>/);
  off42.markupClose(id);
});

await check('a Markup view edit is one source step; the diff keeps untouched text out', () => {
  const id = off42.markupOpen(encode('# A\n\nB\n'), 'md');
  const page = mirror(id);
  const history = new MarkupHistory();
  const edited = '# A\n\nB and C\n\n- item\n';
  const diff = sourceDiff(off42.markupSource(id), edited);
  assert.deepEqual(diff, { from: 6, to: 6, text: ' and C\n\n- item' });
  page.apply({ op: 'source', ...diff }, false, history);
  assert.equal(off42.markupSource(id), edited);
  assert.equal(page.text(), off42.markupText(id));
  assert.equal(sourceDiff('same', 'same'), null);
  off42.markupClose(id);
});

await check('Save As another format converts the Markdown/HTML text through the document path', () => {
  const docx = off42.documentConvert(encode(MD.replace('![pic](img.png)\n', '')), 'md', 'docx', false);
  assert.equal(String.fromCharCode(docx[0], docx[1]), 'PK');
  const txt = decode(off42.documentConvert(encode('Line one\nLine two\n'), 'txt', 'html', false));
  assert.match(txt, /Line one/);
});

const PNG = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==';
const prepare = (text, kind, embedded) => {
  const id = off42.markupOpen(encode(text), kind);
  const out = convertibleSource(off42.markupSource(id), blocks(id), kind === 'html', embedded);
  off42.markupClose(id);
  return out;
};

await check('Download as another format: pictures the page cannot read become their alt text, inserted ones are embedded', () => {
  // A picture next to the file cannot be read by a web page and the engine refuses it as is.
  assert.throws(() => off42.documentConvert(encode(MD), 'md', 'docx', false));
  const plain = prepare(MD, 'md');
  assert.doesNotMatch(plain, /img\.png/);
  assert.match(plain, /\npic\n/);
  for (const to of ['docx', 'odt', 'rtf']) {
    const out = off42.documentConvert(encode(plain), 'md', to, false);
    assert.ok(out.length > 0, to);
  }
  // Raw <img> inside Markdown (not a picture block of the parse) and remote pictures go the same way.
  const raw = prepare('Text\n\n<img src="x.png" alt="Logo">\n\n![far](https://example.com/a.png)\n', 'md');
  assert.doesNotMatch(raw, /x\.png|example\.com/);
  assert.equal(String.fromCharCode(...off42.documentConvert(encode(raw), 'md', 'docx', false).slice(0, 2)), 'PK');
  // A picture inserted in this tab is embedded as a data URL, and the copy keeps it.
  const embedded = prepare(MD, 'md', (src) => src === 'img.png' ? PNG : null);
  assert.match(embedded, /!\[pic\]\(data:image\/png;base64,/);
  const withPicture = off42.documentConvert(encode(embedded), 'md', 'docx', false);
  assert.ok(withPicture.length > off42.documentConvert(encode(plain), 'md', 'docx', false).length);
  assert.equal(pictureAlt('![a \\] b](x.png)'), 'a ] b');
  assert.equal(pictureAlt('<img alt="Hi" src=x>'), 'Hi');
});

await check('Download as another format from HTML: a picture inside a line falls back to a copy without pictures', () => {
  const page = '<html><body><h1>T</h1><p>Before <img src="a.png" alt="Logo"> after</p></body></html>';
  const prepared = prepare(page, 'html');
  assert.doesNotMatch(prepared, /<img/);
  assert.match(prepared, /Before Logo after/);
  assert.equal(String.fromCharCode(...off42.documentConvert(encode(prepared), 'html', 'odt', false).slice(0, 2)), 'PK');
  const inline = prepare(page, 'html', () => PNG);
  let converted;
  try {
    converted = off42.documentConvert(encode(inline), 'html', 'docx', false);
  } catch {
    // What the page does when the engine still refuses: every picture removed.
    converted = off42.documentConvert(encode(withoutImgTags(prepare(page, 'html'), true, false)), 'html', 'docx', false);
  }
  assert.equal(String.fromCharCode(converted[0], converted[1]), 'PK');
});

await check('text editor history: typing and deleting in a row are one step each; Undo/Redo restore text and selection', () => {
  const h = new TextHistory();
  let text = '';
  const edit = (from, to, insert, kind) => {
    const before = [from, to];
    const old = text.slice(from, to);
    text = text.slice(0, from) + insert + text.slice(to);
    h.record(from, old, insert, before, [from + insert.length, from + insert.length], kind);
  };
  const step = (e) => { text = text.slice(0, e.from) + e.text + text.slice(e.to); return e.select; };
  assert.equal(h.canUndo, false);
  for (const [i, ch] of [...'Hello'].entries()) edit(i, i, ch, 'type');
  edit(5, 5, '\n', 'type');
  for (const [i, ch] of [...'ab'].entries()) edit(6 + i, 6 + i, ch, 'type');
  edit(7, 8, '', 'delete');
  edit(6, 7, '', 'delete');
  assert.equal(text, 'Hello\n');
  assert.equal(h.canUndo, true);
  assert.deepEqual(step(h.undo()), [7, 8]); // the selection before the run's first deletion
  assert.equal(text, 'Hello\nab');
  step(h.undo());
  assert.equal(text, 'Hello\n');
  step(h.undo());
  assert.equal(text, 'Hello');
  assert.deepEqual(step(h.undo()), [0, 0]);
  assert.equal(text, '');
  assert.equal(h.canUndo, false);
  assert.equal(h.canRedo, true);
  step(h.redo());
  assert.equal(text, 'Hello');
  // A new edit drops the redo steps; a moved caret starts a new typing step.
  edit(5, 5, '!', 'type');
  assert.equal(h.canRedo, false);
  h.caret(0, 0);
  edit(0, 0, '>', 'type');
  step(h.undo());
  assert.equal(text, 'Hello!');
  step(h.undo());
  assert.equal(text, 'Hello');
  // Engine edits (Return, Tab, comments) and replacements are steps of their own.
  edit(0, 5, 'Bye', 'other');
  edit(3, 3, 'x', 'type');
  step(h.undo());
  assert.equal(text, 'Bye');
  step(h.undo());
  assert.equal(text, 'Hello');
  h.clear();
  assert.equal(h.canUndo || h.canRedo, false);
});

await check('text files: CRLF and BOM are kept, UTF-16 and Windows-1251 round-trip, the language is detected', () => {
  const crlf = new Uint8Array([0xef, 0xbb, 0xbf, ...encode('def f():\r\n    return 1\r\n')]);
  const file = JSON.parse(off42.sourceOpen(crlf, 'a.py'));
  assert.equal(file.language, 'python');
  assert.equal(file.lineEnding, 'crlf');
  assert.equal(file.bom, true);
  assert.equal(file.text, 'def f():\n    return 1\n');
  assert.equal(fileDetails('Python', file), 'Python · UTF-8 BOM · CRLF');
  assert.deepEqual([...off42.sourceSave(file.text, JSON.stringify(file))], [...crlf]);
  const edited = off42.sourceSave(file.text + 'x = 2\n', JSON.stringify(file));
  assert.ok(decode(edited).endsWith('\r\nx = 2\r\n'));
  const utf16 = new Uint8Array([0xff, 0xfe, ...[...'hi\n'].flatMap((c) => [c.charCodeAt(0), 0])]);
  const u = JSON.parse(off42.sourceOpen(utf16, 'notes.txt'));
  assert.equal(u.encoding, 'utf-16le');
  assert.equal(u.language, 'text');
  assert.deepEqual([...off42.sourceSave(u.text, JSON.stringify(u))], [...utf16]);
  const cp1251 = new Uint8Array([0xcf, 0xf0, 0xe8, 0xe2, 0xe5, 0xf2, 0x0a]);
  const w = JSON.parse(off42.sourceOpen(cp1251, 'ru.txt'));
  assert.equal(w.text, 'Привет\n');
  assert.deepEqual([...off42.sourceSave(w.text, JSON.stringify(w))], [...cp1251]);
});

await check('editor keys: Return keeps and deepens indentation, Tab/Shift-Tab shift lines, Toggle Comment', () => {
  const edit = (json, text) => {
    const e = JSON.parse(json);
    return { text: text.slice(0, e.from) + e.text + text.slice(e.to), selection: e.selection };
  };
  const py = 'def f():';
  const a = edit(off42.sourceNewline(py, 8, 8, 'python', '    '), py);
  assert.equal(a.text, 'def f():\n    ');
  assert.deepEqual(a.selection, [13, 13]);
  const two = 'a\nb';
  const b = edit(off42.sourceTab(two, 0, 3, '  '), two);
  assert.equal(b.text, '  a\n  b');
  const c = edit(off42.sourceShift(b.text, 0, b.text.length, false, '  '), b.text);
  assert.equal(c.text, 'a\nb');
  const d = edit(off42.sourceComment('x = 1', 0, 0, 'python'), 'x = 1');
  assert.equal(d.text, '# x = 1');
  assert.equal(off42.sourceComment('plain', 0, 0, 'text'), 'null');
  assert.equal(off42.sourceIndentUnit('{\n\tx\n}', 'json'), '\t');
});

await check('colouring: tokens by line, shifted through an edit; line/column and find', () => {
  const text = 'x = 1 # hi\ny = "s"';
  const tokens = JSON.parse(off42.sourceTokens(text, 'python'));
  const lines = highlightLines(text, tokens);
  assert.equal(lines.length, 2);
  assert.match(lines[0], /<span class="tn">1<\/span>/);
  assert.match(lines[0], /<span class="tc"># hi<\/span>/);
  assert.match(lines[1], /<span class="ts">&quot;s&quot;<\/span>/);
  assert.deepEqual(highlightLines('<a>\n', []), ['&lt;a&gt;', '']);
  assert.deepEqual(shiftTokens([0, 1, 4, 4, 5, 3, 8, 9, 1], 2, 1, 3), [0, 1, 4, 6, 7, 3, 10, 11, 1]);
  assert.deepEqual(shiftTokens([0, 3, 4], 1, 1, 0), []);
  assert.deepEqual(lineColumn('ab\ncd', 4), { line: 2, column: 2 });
  assert.equal(lineStart('ab\ncd\nef', 3), 6);
  assert.equal(lineStart('ab', 9), 0);
  assert.deepEqual(findAll('One one ONE', 'one', false), [[0, 3], [4, 7], [8, 11]]);
  assert.deepEqual(findAll('One one ONE', 'one', true), [[4, 7]]);
  assert.deepEqual(findAll('a.b a+b', '.', true), [[1, 2]]);
  assert.deepEqual(locate([0, 4, 9], [{ text: 'abc' }, { text: 'defg' }, { text: '' }], 8), { index: 1, offset: 4 });
});

console.log(`${passed} checks passed`);
