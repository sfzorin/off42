// DOC42 text files in the browser (apps/text-documents.ts, code-editor.ts, doc-views.ts): Markdown/HTML edited as
// their own text in the Continuous view and in the Text view, and plain-text/source files in the text editor (Text
// only). Save As… converts the open file. Each step goes through real keys, controls and menus, then checks the
// downloaded bytes.
//
/** An 8×8 red PNG, made here (no picture files are read from outside the repository). */
function redPng() {
  const table = Array.from({ length: 256 }, (_, n) => {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    return c >>> 0;
  });
  const crc = (bytes) => {
    let c = 0xffffffff;
    for (const b of bytes) c = table[(c ^ b) & 255] ^ (c >>> 8);
    return (c ^ 0xffffffff) >>> 0;
  };
  const chunk = (type, data) => {
    const body = Buffer.concat([Buffer.from(type), data]);
    const out = Buffer.alloc(body.length + 8);
    out.writeUInt32BE(data.length, 0);
    body.copy(out, 4);
    out.writeUInt32BE(crc(body), body.length + 4);
    return out;
  };
  const header = Buffer.alloc(13);
  header.writeUInt32BE(8, 0);
  header.writeUInt32BE(8, 4);
  header[8] = 8;
  header[9] = 2;
  const rows = Buffer.alloc(8 * 25);
  for (let y = 0; y < 8; y++) for (let x = 0; x < 8; x++) rows[y * 25 + 1 + x * 3] = 255;
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', header), chunk('IDAT', deflateSync(rows)),
    chunk('IEND', Buffer.alloc(0))]);
}

const FIXTURES = join(dirname(fileURLToPath(import.meta.url)), '../../rust/crates/doc42-core/fixtures');

/**
 * Save As PDF with the fonts the text needs (fetched from the app's own fonts/ folders only, then from the cache when
 * offline), pictures inserted into a Markdown file, and the formats DOC42 opens but treats specially: EPUB (Continuous
 * only, saved as EPUB) and Word 97 .doc (Pages and Continuous; saved through Save As as .docx).
 */
export async function checkPrintFonts(page, { app, ready }) {
  const root = '#documents';
  const origin = new URL(app).origin;
  const open = async (p, name, bytes) => {
    await p.setInputFiles('#file-input-documents', { name, mimeType: 'application/octet-stream', buffer: Buffer.from(bytes) });
    // An edited file asks before it is replaced.
    await p.waitForSelector('#confirm[open]', { timeout: 1500 }).then(() => p.click('#confirm-ok'), () => {});
    await p.waitForFunction((stem) => document.querySelector('#documents .file-name')?.value === stem
      && !document.querySelector('#documents .editor-body > .loading') && document.querySelector('#documents .doc-view'),
    name.replace(/\.[^.]+$/, ''));
  };
  const download = async (p, action) => {
    const [d] = await Promise.all([p.waitForEvent('download', { timeout: 120_000 }), action()]);
    return { name: d.suggestedFilename(), bytes: readFileSync(await d.path()) };
  };
  const menu = async (p, path) => {
    await p.click(`${root} .menubar-item:text-is("${path[0]}")`);
    for (const label of path.slice(1)) await p.locator(`.menu .menu-item:has(.menu-label:text-is("${label}"))`).last().click();
  };
  const saveAsPdf = async (p) => {
    await menu(p, ['File', 'Save As…']);
    await p.waitForSelector('dialog.save-as-dialog[open]');
    await p.selectOption('dialog.save-as-dialog select', 'pdf');
    return download(p, () => p.click('dialog.save-as-dialog button[type="submit"]'));
  };
  const views = (p) => p.$$eval(`${root} .doc-status .doc-view-switch button`, (bs) => bs.map((b) => b.dataset.view));
  const SCRIPTS = '# Привет мир\n\nمرحبا بالعالم\n\n你好世界\n\nSmile 😀\n';
  const printed = (pages) => pages.join('\n').normalize('NFKC').replace(/\s/g, '');

  // 1. Arabic, Chinese and Cyrillic: the PDF has every letter; only same-origin font files are fetched, the Arabic and
  //    Chinese Noto files and Noto Emoji among them; a notice shows while they download, and nothing falls back.
  const requests = [];
  const record = (r) => requests.push(r.url());
  page.on('request', record);
  await page.goto(app + 'en/documents/');
  await ready(page);
  await open(page, 'scripts.md', SCRIPTS);
  const firstNotices = [];
  await page.exposeFunction('noteFirstSnack', (text) => firstNotices.push(text));
  await page.evaluate(() => new MutationObserver(() => window.noteFirstSnack(document.querySelector('#snackbar')?.textContent ?? ''))
    .observe(document.querySelector('#snackbar'), { childList: true, subtree: true, characterData: true }));
  const first = await saveAsPdf(page);
  page.off('request', record);
  assert.equal(first.name, 'scripts.pdf');
  const fonts = requests.filter((u) => /\/fonts\//.test(u));
  assert.ok(requests.every((u) => u.startsWith(origin) || /^(data|blob):/.test(u)), `requests leave the origin: ${requests.filter((u) => !u.startsWith(origin)).join(', ')}`);
  assert.ok(fonts.every((u) => new URL(u).pathname.startsWith('/app/fonts/')), fonts.join(', '));
  for (const file of ['scripts/NotoSansArabic-Regular.ttf', 'scripts/NotoSansSC-Regular.ttf', 'scripts/NotoEmoji-Regular.ttf']) {
    assert.ok(fonts.some((u) => new URL(u).pathname === `/app/fonts/${file}`), `${file} fetched: ${fonts.join(', ')}`);
  }
  const text = printed(await pdfText(first.bytes));
  for (const word of ['Приветмир', '你好世界', 'Smile😀']) assert.ok(text.includes(word), `${word} in ${text}`);
  for (const letter of 'مرحبالع') assert.ok(text.includes(letter), `Arabic ${letter} in ${text}`);
  const downloading = firstNotices.find((n) => /Downloading fonts for/.test(n)) ?? '';
  assert.match(downloading, /Arabic/, firstNotices.join(' | '));
  assert.match(downloading, /Han|Chinese/, firstNotices.join(' | '));
  assert.ok(!firstNotices.some((n) => /could not be loaded/.test(n)), `no font fell back: ${firstNotices.join(' | ')}`);

  // 2. A second page (a fresh engine) offline: the fonts come from the cache, nothing is requested, same letters.
  const context = page.context();
  const second = await context.newPage();
  const later = [];
  second.on('request', (r) => later.push(r.url()));
  await second.goto(app + 'en/documents/');
  await ready(second);
  later.length = 0;
  await context.setOffline(true);
  try {
    await open(second, 'scripts.md', SCRIPTS);
    const notices = [];
    await second.exposeFunction('noteSnack', (text) => notices.push(text));
    await second.evaluate(() => new MutationObserver(() => window.noteSnack(document.querySelector('#snackbar')?.textContent ?? ''))
      .observe(document.querySelector('#snackbar'), { childList: true, subtree: true, characterData: true }));
    const offline = await saveAsPdf(second);
    const again = printed(await pdfText(offline.bytes));
    for (const word of ['Приветмир', '你好世界', 'Smile😀']) assert.ok(again.includes(word), `offline: ${word} in ${again}`);
    for (const letter of 'مرحبالع') assert.ok(again.includes(letter), `offline: Arabic ${letter}`);
    assert.deepEqual(later.filter((u) => /\/fonts\/scripts\//.test(u)), [], 'no font downloads offline');
    assert.ok(!notices.some((n) => /Downloading fonts/.test(n)), notices.join(' | '));
  } finally {
    await context.setOffline(false);
    await second.close();
  }

  // 3. Markdown with a picture inserted in this tab (referred to by a relative name): the PDF draws the picture.
  await open(page, 'picture.md', '# Picture\n\nBefore the dot.\n');
  await page.click(`${root} .md-page p`);
  await page.keyboard.press('End');
  await page.setInputFiles(`${root} input[type="file"][accept="image/*"]`, { name: 'dot.png', mimeType: 'image/png', buffer: redPng() });
  await page.waitForSelector(`${root} .md-image img`);
  const withPicture = await saveAsPdf(page);
  let images = 0;
  await pdfText(withPicture.bytes, (engine, pdfPage) => {
    for (let i = 0; i < engine.FPDFPage_CountObjects(pdfPage); i++) {
      if (engine.FPDFPageObj_GetType(engine.FPDFPage_GetObject(pdfPage, i)) === 3) images++;
    }
  });
  assert.ok(images >= 1, 'the PDF draws the picture');
  assert.ok(printed(await pdfText(withPicture.bytes)).includes('Beforethedot.'));

  // 4. EPUB: Continuous only (no view buttons), saved as EPUB; EPUB is among the Save As formats.
  await open(page, 'book.epub', readFileSync(join(FIXTURES, 'epub3-sample.epub')));
  await page.waitForSelector(`${root} .doc-canvas.continuous`);
  assert.deepEqual(await views(page), []);
  await page.click(`${root} .menubar-item:text-is("View")`);
  const viewItems = await page.locator('.menu .menu-item .menu-label').allTextContents();
  assert.ok(!viewItems.includes('Pages'), viewItems.join(', '));
  await page.keyboard.press('Escape');
  // An edit is saved in the book itself: the downloaded EPUB reopens with it.
  await page.click(`${root} .doc-page [data-para]:has-text("Привет")`);
  await page.keyboard.press('End');
  await page.keyboard.type(' EPUBMARK');
  await page.waitForSelector(`${root} .doc-page:has-text("EPUBMARK")`);
  const book = await download(page, () => page.keyboard.press('ControlOrMeta+s'));
  assert.equal(book.name, 'book.epub');
  assert.equal(book.bytes.subarray(0, 2).toString(), 'PK');
  assert.ok(book.bytes.includes(Buffer.from('application/epub+zip')), 'an EPUB package');
  await open(page, 'book.epub', book.bytes);
  await page.waitForSelector(`${root} .doc-page:has-text("EPUBMARK")`);
  await page.waitForSelector(`${root} .doc-canvas.continuous`);
  await menu(page, ['File', 'Save As…']);
  await page.waitForSelector('dialog.save-as-dialog[open]');
  assert.equal(await page.inputValue('dialog.save-as-dialog select'), 'epub');
  assert.ok((await page.$$eval('dialog.save-as-dialog option', (os) => os.map((o) => o.value))).includes('epub'));
  assert.equal(await page.locator('dialog.save-as-dialog .save-as-note').count(), 0);
  await page.click('dialog.save-as-dialog button:text-is("Cancel")');

  // 5. Word 97: Pages and Continuous; Save opens Save As on Word (.docx) with the line, and the .docx becomes the file.
  await open(page, 'old.doc', readFileSync(join(FIXTURES, 'word97-basic.doc')));
  await page.waitForSelector(`${root} .doc-page:has-text("Hello")`);
  assert.deepEqual(await views(page), ['pages', 'continuous']);
  assert.equal(await page.textContent(`${root} .format-badge`), '.doc');
  await page.keyboard.press('ControlOrMeta+s');
  await page.waitForSelector('dialog.save-as-dialog[open]');
  assert.equal(await page.inputValue('dialog.save-as-dialog select'), 'docx');
  assert.equal(await page.textContent('dialog.save-as-dialog .save-as-note'), 'Word 97 files are saved as .docx.');
  assert.equal(await page.textContent('dialog.save-as-dialog .save-as-ext'), '.docx');
  assert.ok(!(await page.$$eval('dialog.save-as-dialog option', (os) => os.map((o) => o.value))).includes('doc'));
  const word = await download(page, () => page.click('dialog.save-as-dialog button[type="submit"]'));
  assert.equal(word.name, 'old.docx');
  assert.equal(word.bytes.subarray(0, 2).toString(), 'PK');
  await page.waitForFunction(() => document.querySelector('#documents .format-badge')?.textContent === '.docx'
    && document.querySelector('#documents .doc-page')?.textContent.includes('Hello'));
}

// Standalone: node test/text-files-ui.mjs [--dir dist]   (after `npm run build`; needs Playwright's Chromium)
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { deflateSync } from 'node:zlib';
import { pdfText } from './editor-regressions.mjs';
import { withoutFilePickers } from './frame.mjs';

const MD = '# Notes\n\nSome **bold** text and a [link](https://off42.cc).\n\n- one\n- two\n';

export async function checkTextFiles(page, { app, ready }) {
  const root = '#documents';
  const surface = `${root} .md-page`;
  const open = async (name, bytes) => {
    await page.setInputFiles(`#file-input-documents`, { name, mimeType: 'application/octet-stream', buffer: Buffer.from(bytes) });
    await page.waitForFunction((stem) => document.querySelector('#documents .file-name')?.value === stem
      && !document.querySelector('#documents .editor-body > .loading'), name.replace(/\.[^.]+$/, ''));
  };
  const download = async (action) => {
    const [d] = await Promise.all([page.waitForEvent('download'), action()]);
    return { name: d.suggestedFilename(), bytes: readFileSync(await d.path()) };
  };
  const save = () => download(() => page.keyboard.press('ControlOrMeta+s'));
  const menu = async (path) => {
    await page.click(`${root} .menubar-item:text-is("${path[0]}")`);
    for (const label of path.slice(1)) await page.locator(`.menu .menu-item:has(.menu-label:text-is("${label}"))`).last().click();
  };
  const blockTexts = () => page.$$eval(`${surface} > .md-block`, (bs) => bs.map((b) => b.textContent));
  const caretAtEndOf = (needle) => page.evaluate(([selector, needle]) => {
    const page = document.querySelector(selector);
    // The needle may span several text nodes (e.g. "a link." crosses the <a> element).
    const walker = document.createTreeWalker(page, NodeFilter.SHOW_TEXT);
    const nodes = [];
    for (let node = walker.nextNode(); node; node = walker.nextNode()) nodes.push(node);
    const at = nodes.map((n) => n.data).join('').indexOf(needle);
    if (at < 0) throw new Error(`no ${needle}`);
    let end = at + needle.length;
    for (const node of nodes) {
      if (end <= node.data.length) {
        page.focus();
        return document.getSelection().setBaseAndExtent(node, end, node, end);
      }
      end -= node.data.length;
    }
    throw new Error(`no ${needle}`);
  }, [surface, needle]);
  /** The view buttons in the status bar (their `data-view`), or [] when the format has a single view. */
  const views = () => page.$$eval(`${root} .doc-status .doc-view-switch button`, (bs) => bs.map((b) => b.dataset.view));
  const checkedView = () => page.getAttribute(`${root} .doc-view-switch [aria-checked="true"]`, 'aria-label');
  /** File ▸ Save As…: chooses the format (after `check` looks at the dialog) and saves; resolves with the download. */
  const saveAs = async (ext, check) => {
    await menu(['File', 'Save As…']);
    await page.waitForSelector('dialog.save-as-dialog[open]');
    await page.selectOption('dialog.save-as-dialog select', ext);
    await check?.();
    return download(() => page.click('dialog.save-as-dialog button[type="submit"]'));
  };
  const reopenedAs = (name) => page.waitForFunction((name) => {
    const editor = document.querySelector('#documents .editor:not([hidden])');
    const dot = name.lastIndexOf('.');
    return editor?.querySelector('.file-name')?.value === name.slice(0, dot) && editor.querySelector('.format-badge')?.textContent === name.slice(dot)
      && !editor.querySelector('.editor-body > .loading') && editor.querySelector('.doc-view');
  }, name);
  /** The assistant's launcher sits above the status bar: their boxes do not overlap. */
  const launcherClear = async () => {
    const [a, b] = [await page.locator(`${root} .assistant-launcher`).boundingBox(), await page.locator(`${root} .doc-status`).boundingBox()];
    assert.ok(a && b, 'launcher and status bar are visible');
    assert.ok(a.y + a.height <= b.y, `launcher ${JSON.stringify(a)} overlaps the status bar ${JSON.stringify(b)}`);
  };
  const code = `${root} .code-input`;
  const codeValue = () => page.inputValue(code);
  const caretInCode = (pos) => page.$eval(code, (ta, pos) => { ta.focus(); ta.setSelectionRange(pos, pos); }, pos);

  await page.goto(app + 'en/documents/');
  await ready(page);

  // 1. Markdown opens in the Continuous view, drawn from the engine's blocks; Download returns the file unchanged.
  await open('notes.md', MD);
  await page.waitForSelector(`${surface}[contenteditable="true"]`);
  assert.deepEqual(await blockTexts(), ['Notes', 'Some bold text and a link.', '•one', '•two']);
  assert.equal(await page.locator(`${surface} h1`).count(), 1);
  assert.equal(await page.locator(`${surface} .md-strong`).textContent(), 'bold');
  assert.equal(await page.locator(`${surface} a.md-link`).getAttribute('href'), null, 'links are never followed');
  // Views: Continuous and Text only, at the end of the status bar right before the zoom; Continuous has no paper.
  assert.deepEqual(await views(), ['continuous', 'text']);
  assert.equal(await checkedView(), 'Continuous');
  assert.deepEqual(await page.$$eval(`${root} .doc-view-switch button`, (bs) => bs.map((b) => [b.getAttribute('aria-label'), b.title])),
    [['Continuous', `Continuous (${process.platform === 'darwin' ? '⌥⌘2' : 'Ctrl+Alt+2'})`], ['Text', `Text (${process.platform === 'darwin' ? '⌥⌘3' : 'Ctrl+Alt+3'})`]]);
  assert.equal(await page.$eval(`${root} .doc-status .doc-view-switch`, (s) => s.nextElementSibling?.classList.contains('zoom-button')
    && s.parentElement.lastElementChild === s.nextElementSibling), true, 'the view buttons are just before the zoom, which ends the status bar');
  assert.equal(await page.locator(`${root} .toolbar .zoom-button`).count(), 0, 'the zoom moved to the status bar');
  assert.ok((await page.locator(surface).boundingBox()).width > 1000, 'Continuous follows the window, not an A4 page');
  await launcherClear();
  assert.deepEqual((await save()).bytes.toString(), MD, 'unedited Markdown saves byte for byte');

  // 2. Typing, Enter and Backspace become source edits; Undo is one step per typing run; Redo brings it back.
  await caretAtEndOf('a link.');
  await page.keyboard.type('!');
  await page.keyboard.press('Enter');
  await page.keyboard.type('Second');
  await page.waitForFunction((s) => [...document.querySelectorAll(`${s} > .md-block`)].some((b) => b.textContent === 'Second'), surface);
  await page.waitForSelector(`${root} .save-state:text-is("Edited")`);
  let saved = (await save()).bytes.toString();
  assert.match(saved, /\[link\]\(https:\/\/off42\.cc\)\.!\n\nSecond\n\n- one/);
  await page.waitForSelector(`${root} .save-state:text-is("Saved")`);
  await page.keyboard.press('Backspace');
  await page.keyboard.press('ControlOrMeta+z');
  await page.waitForFunction((s) => [...document.querySelectorAll(`${s} > .md-block`)].some((b) => b.textContent === 'Second'), surface);
  await page.keyboard.press('ControlOrMeta+z');
  await page.waitForFunction((s) => ![...document.querySelectorAll(`${s} > .md-block`)].some((b) => b.textContent.includes('Second')), surface);
  await page.keyboard.press('ControlOrMeta+Shift+z');
  await page.waitForFunction((s) => [...document.querySelectorAll(`${s} > .md-block`)].some((b) => b.textContent === 'Second'), surface);

  // 3. Bold, heading and list commands from the toolbar change the markup, not just the look.
  await page.evaluate((s) => {
    const block = [...document.querySelectorAll(`${s} > .md-block`)].find((b) => b.textContent === 'Second');
    const text = block.querySelector('[data-r]').firstChild;
    block.closest('.md-page').focus();
    document.getSelection().setBaseAndExtent(text, 0, text, 6);
  }, surface);
  await page.click(`${root} .toolbar button[aria-label^="Bold"]`);
  await page.waitForSelector(`${surface} .md-strong:text-is("Second")`);
  assert.equal(await page.getAttribute(`${root} .toolbar button[aria-label^="Bold"]`, 'aria-pressed'), 'true');
  await page.click(`${root} .style-button`);
  await page.click('.menu .menu-item:has-text("Heading 2")');
  await page.waitForSelector(`${surface} h2:has(.md-strong:text-is("Second"))`);
  await page.click(`${root} .toolbar button[aria-label="Numbered list"]`);
  saved = (await save()).bytes.toString();
  assert.match(saved, /\n1\. ## \*\*Second\*\*\n/);
  assert.equal(await page.locator(`${root} .toolbar button[aria-label^="Underline"]`).count(), 0, 'no underline in Markdown');

  // 4. Insert Link through its dialog; Edit Link offers Remove Link.
  await caretAtEndOf('Notes');
  await menu(['Insert', 'Insert Link']);
  await page.fill('dialog.text-dialog input[aria-label="Text"]', 'site');
  await page.fill('dialog.text-dialog input[aria-label="Address"]', 'www.example.org');
  await page.click('dialog.text-dialog button[type="submit"]');
  await page.waitForSelector(`${surface} a.md-link:text-is("site")`);
  saved = (await save()).bytes.toString();
  assert.match(saved, /^# Notes\[site\]\(https:\/\/www\.example\.org\)\n/);

  // 5. Text: the source in the text editor; an edit there is one Undo step back in Continuous (⌥⌘/Ctrl+Alt+2).
  await page.click(`${root} .doc-view-switch button[aria-label="Text"]`);
  assert.equal(await checkedView(), 'Text');
  await page.waitForSelector(`${code}:visible`);
  assert.equal(await codeValue(), saved);
  assert.match(await page.textContent(`${root} .doc-status`), /Line 1, Column 1/);
  assert.match(await page.textContent(`${root} .doc-status`), /Markdown · UTF-8 · LF/);
  await caretInCode((await codeValue()).length);
  await page.keyboard.press('Enter');
  await page.keyboard.type('Tail paragraph');
  await page.click(`${root} .menubar-item:text-is("View")`);
  assert.deepEqual((await page.locator('.menu .menu-item .menu-label').allTextContents()).filter((l) => ['Pages', 'Continuous', 'Text'].includes(l)),
    ['Continuous', 'Text'], 'the View menu offers the views of this format');
  await page.keyboard.press('Escape');
  await page.click(code);
  await page.keyboard.press('ControlOrMeta+Alt+Digit2');
  await page.waitForFunction((s) => [...document.querySelectorAll(`${s} > .md-block`)].some((b) => b.textContent === 'Tail paragraph'), surface);
  await page.keyboard.press('ControlOrMeta+z');
  await page.waitForFunction((s) => ![...document.querySelectorAll(`${s} > .md-block`)].some((b) => b.textContent === 'Tail paragraph'), surface);

  assert.equal(await checkedView(), 'Continuous');
  await page.keyboard.press('ControlOrMeta+Alt+Digit3');
  await page.waitForSelector(`${code}:visible`);
  await page.keyboard.press('ControlOrMeta+Alt+Digit2');
  await page.waitForSelector(`${surface}:visible`);
  assert.equal((await save()).bytes.toString(), saved, 'Undo returned to the saved text');

  // 6. No Download as/Export: File ▸ Save As… lists the formats (the current one chosen), says what a format drops,
  //    and saving as Word converts: the open file becomes notes.docx with Word's views and tools.
  await page.click(`${root} .menubar-item:text-is("File")`);
  const fileItems = await page.locator('.menu .menu-item .menu-label').allTextContents();
  assert.ok(fileItems.includes('Save As…'), fileItems.join(', '));
  assert.ok(!fileItems.some((l) => /Download as|Export/.test(l)), fileItems.join(', '));
  await page.keyboard.press('Escape');
  const docx = await saveAs('docx', async () => {
    const dialog = 'dialog.save-as-dialog';
    assert.deepEqual(await page.$$eval(`${dialog} option`, (os) => os.map((o) => o.value)), ['docx', 'odt', 'rtf', 'epub', 'md', 'html', 'txt', 'pdf']);
    await page.selectOption(`${dialog} select`, 'pdf');
    assert.equal(await page.textContent(`${dialog} .save-as-loss`), "PDF can't be edited. This window stays with notes.md; the PDF is saved alongside.");
    assert.equal(await page.textContent(`${dialog} .save-as-ext`), '.pdf');
    await page.selectOption(`${dialog} select`, 'md');
    assert.equal(await page.isHidden(`${dialog} .save-as-loss`), true, 'Markdown to Markdown loses nothing');
    await page.selectOption(`${dialog} select`, 'txt');
    assert.equal(await page.textContent(`${dialog} .save-as-loss`), 'Plain text keeps only the text; all formatting is dropped.');
    assert.equal(await page.textContent(`${dialog} .save-as-ext`), '.txt');
    await page.selectOption(`${dialog} select`, 'docx');
    assert.equal(await page.isHidden(`${dialog} .save-as-loss`), true);
    assert.equal(await page.textContent(`${dialog} .save-as-ext`), '.docx');
  });
  assert.equal(docx.name, 'notes.docx');
  assert.equal(docx.bytes.subarray(0, 2).toString(), 'PK');
  await reopenedAs('notes.docx');
  await page.waitForSelector(`${root} .doc-page h1:has-text("Notes")`);
  assert.deepEqual(await views(), ['pages', 'continuous']);
  assert.equal(await checkedView(), 'Pages');
  assert.equal(await page.locator(`${root} .doc-canvas.continuous`).count(), 0);
  assert.ok(await page.locator(`${root} .toolbar button[aria-label^="Underline"]`).count(), 'Word tools');
  await launcherClear();
  await page.click(`${root} .doc-page`);
  await page.keyboard.press('ControlOrMeta+Alt+Digit2');
  await page.waitForSelector(`${root} .doc-canvas.continuous`);
  assert.equal(await checkedView(), 'Continuous');
  assert.ok((await page.locator(`${root} .doc-page`).boundingBox()).width > 1000, 'Continuous Word text follows the window');
  await page.keyboard.press('ControlOrMeta+Alt+Digit1');
  await page.waitForSelector(`${root} .doc-canvas:not(.continuous)`);
  assert.equal(await checkedView(), 'Pages');
  // From Word: Markdown and HTML name what they drop; Cancel keeps the file as it is.
  await menu(['File', 'Save As…']);
  await page.selectOption('dialog.save-as-dialog select', 'md');
  assert.match(await page.textContent('dialog.save-as-dialog .save-as-loss'), /^Markdown keeps headings/);
  await page.selectOption('dialog.save-as-dialog select', 'html');
  assert.equal(await page.textContent('dialog.save-as-dialog .save-as-loss'), 'HTML does not keep page setup, headers or footers.');
  await page.click('dialog.save-as-dialog button:text-is("Cancel")');
  assert.equal(await page.textContent(`${root} .format-badge`), '.docx');
  // Save As ▸ PDF of an edited Word file: the PDF (a copy, laid out as printed) has the unsaved edit; the window stays
  // on notes.docx, still unsaved, in the same view.
  await page.click(`${root} .doc-page h1:has-text("Notes")`);
  await page.keyboard.press('End');
  await page.keyboard.type(' PDFMARKER');
  await page.waitForSelector(`${root} .doc-page h1:has-text("PDFMARKER")`);
  await page.waitForSelector(`${root} .save-state.dirty`);
  const pdf = await saveAs('pdf', async () => {
    assert.deepEqual(await page.$$eval('dialog.save-as-dialog option', (os) => os.map((o) => o.value)), ['docx', 'odt', 'rtf', 'epub', 'md', 'html', 'txt', 'pdf']);
    assert.equal(await page.textContent('dialog.save-as-dialog .save-as-loss'), "PDF can't be edited. This window stays with notes.docx; the PDF is saved alongside.");
  });
  assert.equal(pdf.name, 'notes.pdf');
  assert.equal(pdf.bytes.subarray(0, 5).toString(), '%PDF-');
  const pdfPages = await pdfText(pdf.bytes);
  assert.ok(pdfPages.length >= 1, 'the PDF has pages');
  assert.ok(pdfPages.join('\n').replace(/\s/g, '').includes('PDFMARKER'), pdfPages.join('\n'));
  assert.equal(await page.inputValue(`${root} .file-name`), 'notes');
  assert.equal(await page.textContent(`${root} .format-badge`), '.docx');
  assert.equal(await page.locator(`${root} .save-state.dirty`).count(), 1, 'the Word file is still unsaved');
  assert.deepEqual(await views(), ['pages', 'continuous']);
  assert.equal(await checkedView(), 'Pages');
  await page.waitForSelector(`${root} .doc-page h1:has-text("PDFMARKER")`);
  // The edit is still there to save in Word's format.
  const kept = await save();
  assert.equal(kept.name, 'notes.docx');
  assert.equal(kept.bytes.subarray(0, 2).toString(), 'PK');
  assert.equal(await page.locator(`${root} .save-state.dirty`).count(), 0);
  // The Word view is remembered for Word files, Markdown's for Markdown.
  assert.equal(await page.evaluate(() => localStorage.getItem('off42.documents.view.paged')), 'pages');
  assert.equal(await page.evaluate(() => localStorage.getItem('off42.documents.view.markup')), 'continuous');

  // 7. HTML keeps its tags; Underline exists only there.
  const html = '<!doctype html>\n<html><body>\n<p>Hello <b>bold</b> world</p>\n</body></html>\n';
  await open('page.html', html);
  await page.waitForSelector(`${surface} .md-strong:text-is("bold")`);
  assert.deepEqual(await views(), ['continuous', 'text']);
  assert.equal((await save()).bytes.toString(), html);
  await page.evaluate((s) => {
    const walker = document.createTreeWalker(document.querySelector(s), NodeFilter.SHOW_TEXT);
    for (let n = walker.nextNode(); n; n = walker.nextNode()) {
      const at = n.data.indexOf('world');
      if (at >= 0) { document.querySelector(s).focus(); return document.getSelection().setBaseAndExtent(n, at, n, at + 5); }
    }
  }, surface);
  await page.click(`${root} .toolbar button[aria-label^="Underline"]`);
  await page.waitForSelector(`${surface} .md-underline:text-is("world")`);
  assert.match((await save()).bytes.toString(), /<u>world<\/u>/);

  // 8. A Python file with a BOM and CRLF opens in the code editor: coloured, numbered; Return/Tab/Shift-Tab/Comment
  //    go through the engine; Undo; Go to Line; Wrap Lines is remembered; saving keeps the BOM and CRLF.
  const py = Buffer.concat([Buffer.from([0xef, 0xbb, 0xbf]), Buffer.from('def greet(name):\r\n    return name\r\n')]);
  await open('hello.py', py);
  await page.waitForSelector(`${code}:visible`);
  assert.equal(await page.locator(`${root} .md-page`).count(), 0, 'source files open in the text editor');
  assert.equal(await codeValue(), 'def greet(name):\n    return name\n');
  await page.waitForSelector(`${root} .code-lines .tw`);
  assert.equal(await page.locator(`${root} .code-line`).count(), 3);
  assert.match(await page.textContent(`${root} .doc-status`), /Python · UTF-8 BOM · CRLF/);
  assert.deepEqual(await views(), [], 'source files have the Text view only: no view buttons');
  assert.equal(await page.$eval(`${root} .doc-status`, (s) => s.lastElementChild.classList.contains('zoom-button')), true);
  await caretInCode('def greet(name):\n    return name'.length);
  await page.keyboard.press('Enter');
  await page.waitForFunction((c) => document.querySelector(c).value === 'def greet(name):\n    return name\n    \n', code);
  await page.keyboard.type('x = 1');
  await page.keyboard.press('ControlOrMeta+/');
  await page.waitForFunction((c) => document.querySelector(c).value.includes('    # x = 1'), code);
  await page.keyboard.press('Shift+Tab');
  await page.waitForFunction((c) => document.querySelector(c).value.endsWith('\n# x = 1\n'), code);
  await page.keyboard.press('ControlOrMeta+z');
  await page.waitForFunction((c) => document.querySelector(c).value.endsWith('\n    # x = 1\n'), code);
  await page.keyboard.press('ControlOrMeta+l');
  await page.fill('dialog.text-dialog input', '2');
  await page.keyboard.press('Enter');
  await page.waitForFunction(() => document.querySelector('#documents .doc-status').textContent.includes('Line 2, Column 1'));
  const out = (await save()).bytes;
  assert.deepEqual([...out.subarray(0, 3)], [0xef, 0xbb, 0xbf]);
  assert.equal(out.subarray(3).toString(), 'def greet(name):\r\n    return name\r\n    # x = 1\r\n');
  await menu(['View', 'Wrap Lines']);
  assert.equal(await page.evaluate(() => localStorage.getItem('off42.doc.text.wrap')), '0');
  assert.equal(await page.getAttribute(code, 'wrap'), 'off');

  // 9. No Pages or Continuous for source files: neither the View menu nor ⌥⌘/Ctrl+Alt+1 leaves the text editor.
  await page.click(`${root} .menubar-item:text-is("View")`);
  assert.deepEqual((await page.locator('.menu .menu-item .menu-label').allTextContents()).filter((l) => ['Pages', 'Continuous', 'Text'].includes(l)), []);
  await page.keyboard.press('Escape');
  await page.click(code);
  await page.keyboard.press('ControlOrMeta+Alt+Digit1');
  assert.equal(await page.isVisible(code), true);
  assert.equal(await page.locator(`${root} .doc-page`).count(), 0);
  await launcherClear();

  // 10. A .txt file: plain text editor labelled Text, find and replace all.
  await open('plain.txt', 'alpha beta alpha\n');
  await page.waitForSelector(`${code}:visible`);
  assert.deepEqual(await views(), []);
  await page.click(code);
  await page.keyboard.press('ControlOrMeta+f');
  await page.fill(`${root} .find-bar input[type="search"]`, 'alpha');
  await page.fill(`${root} .find-bar input[type="text"]`, 'gamma');
  await page.click(`${root} .find-bar button:text-is("Replace all")`);
  await page.waitForFunction((c) => document.querySelector(c).value === 'gamma beta gamma\n', code);
  assert.equal((await save()).bytes.toString(), 'gamma beta gamma\n');
  assert.match(await page.textContent(`${root} .doc-status`), /Plain Text · UTF-8 · LF/);

  // 11. The toolbar Undo/Redo follow the editor's own history: off with nothing to undo, typing in a row is one step.
  const undoTool = `${root} .bar-tools button[aria-label^="Undo"]`;
  const redoTool = `${root} .bar-tools button[aria-label^="Redo"]`;
  await open('notes.txt', 'one\n');
  await page.waitForSelector(`${code}:visible`);
  assert.equal(await page.isDisabled(undoTool), true, 'nothing to undo in a file just opened');
  assert.equal(await page.isDisabled(redoTool), true);
  await caretInCode(3);
  await page.keyboard.type(' two');
  await page.waitForFunction((c) => document.querySelector(c).value === 'one two\n', code);
  assert.equal(await page.isDisabled(undoTool), false);
  await page.click(undoTool);
  await page.waitForFunction((c) => document.querySelector(c).value === 'one\n', code);
  assert.equal(await page.isDisabled(undoTool), true, 'the typing run was one step');
  assert.equal(await page.isDisabled(redoTool), false);
  await page.click(redoTool);
  await page.waitForFunction((c) => document.querySelector(c).value === 'one two\n', code);
  await page.keyboard.press('ControlOrMeta+z');
  await page.waitForFunction((c) => document.querySelector(c).value === 'one\n', code);

  // 12. A file known by name alone (no extension) opens in the text editor with its language.
  await open('Makefile', 'all:\n\techo hi\n');
  await page.waitForSelector(`${code}:visible`);
  assert.equal(await codeValue(), 'all:\n\techo hi\n');
  assert.match(await page.textContent(`${root} .doc-status`), /Makefile · UTF-8 · LF/);
  assert.equal((await save()).bytes.toString(), 'all:\n\techo hi\n');
  // DOC42's Open dialog cannot filter by extension: files known only by name must stay selectable.
  assert.equal(await page.getAttribute('#file-input-documents', 'accept'), '');
  // A Rust file: Text only, no view buttons. (The web DOC42 opens no EPUB: nothing to check for it here.)
  await open('main.rs', 'fn main() {}\n');
  await page.waitForSelector(`${code}:visible`);
  assert.deepEqual(await views(), []);
  assert.match(await page.textContent(`${root} .doc-status`), /Rust · UTF-8 · LF/);
  // Save As of a source file: its own format first; Markdown from plain text loses nothing worth a warning.
  await menu(['File', 'Save As…']);
  assert.deepEqual(await page.$$eval('dialog.save-as-dialog option', (os) => os.map((o) => o.value)), ['rs', 'docx', 'odt', 'rtf', 'epub', 'md', 'html', 'txt', 'pdf']);
  assert.equal(await page.inputValue('dialog.save-as-dialog select'), 'rs');
  await page.selectOption('dialog.save-as-dialog select', 'md');
  assert.equal(await page.isHidden('dialog.save-as-dialog .save-as-loss'), true);
  await page.click('dialog.save-as-dialog button:text-is("Cancel")');
  // Plain text: Save As offers PDF too; the PDF has the text and the editor stays on the .txt file.
  await open('plain.txt', 'Plain line PLAINPDF\n');
  await page.waitForSelector(`${code}:visible`);
  const plainPdf = await saveAs('pdf', async () => {
    assert.deepEqual(await page.$$eval('dialog.save-as-dialog option', (os) => os.map((o) => o.value)), ['docx', 'odt', 'rtf', 'epub', 'md', 'html', 'txt', 'pdf']);
    assert.equal(await page.inputValue('dialog.save-as-dialog select'), 'pdf');
    assert.equal(await page.textContent('dialog.save-as-dialog .save-as-loss'), "PDF can't be edited. This window stays with plain.txt; the PDF is saved alongside.");
  });
  assert.equal(plainPdf.name, 'plain.pdf');
  assert.equal(plainPdf.bytes.subarray(0, 5).toString(), '%PDF-');
  assert.ok((await pdfText(plainPdf.bytes)).join('').includes('PLAINPDF'));
  assert.equal(await page.textContent(`${root} .format-badge`), '.txt');
  assert.equal(await codeValue(), 'Plain line PLAINPDF\n');

  // 13. Save As ▸ Word of a Windows-1251 Markdown file: the converter gets the decoded text, not cp1251 bytes
  // (it failed with "invalid utf-8 sequence"); the Word file that opens has the same heading.
  const cp1251 = Buffer.from([0x23, 0x20, 0xcf, 0xf0, 0xe8, 0xe2, 0xe5, 0xf2, 0x0a, 0x0a, 0xec, 0xe8, 0xf0, 0x0a]);
  await open('russian.md', cp1251);
  await page.waitForSelector(`${surface} h1:has-text("Привет")`);
  assert.ok((await save()).bytes.equals(cp1251), 'the open file keeps its encoding');
  const word = await saveAs('docx');
  assert.equal(word.name, 'russian.docx');
  assert.equal(word.bytes.subarray(0, 2).toString(), 'PK');
  await reopenedAs('russian.docx');
  await page.waitForSelector(`${root} .doc-page h1:has-text("Привет")`);
}

// Standalone: node test/text-files-ui.mjs [--dir dist]
if (import.meta.url === `file://${process.argv[1]}`) {
  const { resolve } = await import('node:path');
  const { serveApp } = await import('./serve.mjs');
  const { chromium } = await import('playwright');
  const root = join(dirname(fileURLToPath(import.meta.url)), '..');
  const dir = resolve(process.argv.includes('--dir') ? process.argv[process.argv.indexOf('--dir') + 1] : join(root, 'dist'));
  const server = await serveApp(dir, join(root, 'test/fixtures/hosting-headers'));
  const app = `${server.origin}/app/`;
  const browser = await chromium.launch({ headless: true, executablePath: process.env.CHROMIUM_PATH || undefined });
  const ready = async (page) => page.waitForFunction(() => document.body.dataset.ready === 'true', null, { timeout: 90_000 });
  const context = await browser.newContext({ acceptDownloads: true, viewport: { width: 1440, height: 900 } });
  await context.addInitScript(withoutFilePickers);
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
  let failed = false;
  try {
    await checkTextFiles(page, { app, ready });
    assert.deepEqual(errors, []);
    console.log('ok   text files');
    await checkPrintFonts(page, { app, ready });
    // The offline page logs its failed requests; only page errors and engine errors count here.
    assert.deepEqual(errors.filter((e) => !/ERR_INTERNET_DISCONNECTED|Failed to load resource/.test(e)), []);
    console.log('ok   PDF fonts, pictures, EPUB and Word 97');
  } catch (error) {
    failed = true;
    console.log(`FAIL text files\n${error.stack}`);
    console.log('snackbar:', await page.textContent('#snackbar').catch(() => ''), 'errors:', errors);
    await page.screenshot({ path: join(process.env.TMPDIR ?? '/tmp', 'text-files.png'), fullPage: false }).catch(() => {});
  }
  await context.close();
  await browser.close();
  await server.close();
  process.exit(failed ? 1 : 0);
}
