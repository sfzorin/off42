// DOC42 text files in the browser (apps/text-documents.ts, code-editor.ts): Markdown/HTML edited as their own text
// on the formatted page and in the Markup view, and plain-text/source files in the text editor. Each step goes through
// real keys, controls and menus, then checks the downloaded bytes.
//
// Standalone: node test/text-files-ui.mjs [--dir dist]   (after `npm run build`; needs Playwright's Chromium)
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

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
  const code = `${root} .code-input`;
  const codeValue = () => page.inputValue(code);
  const caretInCode = (pos) => page.$eval(code, (ta, pos) => { ta.focus(); ta.setSelectionRange(pos, pos); }, pos);

  await page.goto(app + 'en/documents/');
  await ready(page);

  // 1. Markdown opens on the formatted page, drawn from the engine's blocks; Download returns the file unchanged.
  await open('notes.md', MD);
  await page.waitForSelector(`${surface}[contenteditable="true"]`);
  assert.deepEqual(await blockTexts(), ['Notes', 'Some bold text and a link.', '•one', '•two']);
  assert.equal(await page.locator(`${surface} h1`).count(), 1);
  assert.equal(await page.locator(`${surface} .md-strong`).textContent(), 'bold');
  assert.equal(await page.locator(`${surface} a.md-link`).getAttribute('href'), null, 'links are never followed');
  assert.equal(await page.locator(`${root} .doc-view-switch [aria-checked="true"]`).textContent(), 'Formatted');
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

  // 5. Formatted | Markup: the source in the text editor; an edit there is one Undo step back in Formatted.
  await page.click(`${root} .doc-view-switch button:text-is("Markup")`);
  await page.waitForSelector(`${code}:visible`);
  assert.equal(await codeValue(), saved);
  assert.match(await page.textContent(`${root} .doc-status`), /Line 1, Column 1/);
  assert.match(await page.textContent(`${root} .doc-status`), /Markdown · UTF-8 · LF/);
  await caretInCode((await codeValue()).length);
  await page.keyboard.press('Enter');
  await page.keyboard.type('Tail paragraph');
  await page.click(`${root} .doc-view-switch button:text-is("Formatted")`);
  await page.waitForFunction((s) => [...document.querySelectorAll(`${s} > .md-block`)].some((b) => b.textContent === 'Tail paragraph'), surface);
  await page.keyboard.press('ControlOrMeta+z');
  await page.waitForFunction((s) => ![...document.querySelectorAll(`${s} > .md-block`)].some((b) => b.textContent === 'Tail paragraph'), surface);

  // 6. Download as ▸ Microsoft Word converts a copy; the open file stays Markdown.
  await page.click(`${root} .menubar-item:text-is("File")`);
  await page.hover('.menu .menu-item:has-text("Download as")');
  const docx = await download(() => page.click('.menu .menu-item:has-text("Microsoft Word")'));
  assert.equal(docx.name, 'notes.docx');
  assert.equal(docx.bytes.subarray(0, 2).toString(), 'PK');
  assert.equal(await page.textContent(`${root} .format-badge`), '.md');
  assert.equal((await save()).bytes.toString(), saved, 'Undo returned to the saved text');

  // 7. HTML keeps its tags; Underline exists only there.
  const html = '<!doctype html>\n<html><body>\n<p>Hello <b>bold</b> world</p>\n</body></html>\n';
  await open('page.html', html);
  await page.waitForSelector(`${surface} .md-strong:text-is("bold")`);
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
  assert.equal(await page.locator(`${root} .doc-view-switch button:text-is("Code")`).getAttribute('aria-checked'), 'true');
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

  // 9. Pages shows the text laid out on printed pages; Code returns to the editor.
  await page.click(`${root} .doc-view-switch button:text-is("Pages")`);
  await page.waitForSelector(`${root} .text-page`);
  assert.match(await page.textContent(`${root} .text-pages`), /def greet/);
  await page.click(`${root} .doc-view-switch button:text-is("Code")`);
  await page.waitForSelector(`${code}:visible`);

  // 10. A .txt file: plain text editor labelled Text, find and replace all.
  await open('plain.txt', 'alpha beta alpha\n');
  await page.waitForSelector(`${root} .doc-view-switch button:text-is("Text")`);
  await page.click(code);
  await page.keyboard.press('ControlOrMeta+f');
  await page.fill(`${root} .find-bar input[type="search"]`, 'alpha');
  await page.fill(`${root} .find-bar input[type="text"]`, 'gamma');
  await page.click(`${root} .find-bar button:text-is("Replace all")`);
  await page.waitForFunction((c) => document.querySelector(c).value === 'gamma beta gamma\n', code);
  assert.equal((await save()).bytes.toString(), 'gamma beta gamma\n');
  assert.match(await page.textContent(`${root} .doc-status`), /Plain Text · UTF-8 · LF/);

  // 11. The toolbar Undo/Redo follow the editor's own history: off with nothing to undo, typing in a row is one step.
  const undoTool = `${root} .toolbar button[aria-label^="Undo"]`;
  const redoTool = `${root} .toolbar button[aria-label^="Redo"]`;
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
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
  let failed = false;
  try {
    await checkTextFiles(page, { app, ready });
    assert.deepEqual(errors, []);
    console.log('ok   text files');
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
