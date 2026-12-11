// Documents editor (apps/documents.ts) scenarios for test/ui.mjs, on a Word file with tracked changes
// (test/fixtures/review.docx): review (show, accept, reject, Undo/Redo, Track Changes off), find and replace, font
// size, text colour, highlight, strikethrough, table cells and structure, a new table, a picture, a signature and
// page setup — each through its real control, then downloaded and reopened through the engine.
// Run by ui.mjs; `node test/documents-ui.mjs` runs only these steps against dist/ (after `npm run build`).
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { fileSave, withoutFilePickers } from './frame.mjs';

const fixture = join(dirname(fileURLToPath(import.meta.url)), 'fixtures', 'review.docx');

function helpers(page) {
  const root = '#documents .doc-page';
  const texts = () => page.$$eval(`${root} [data-para]`, (ps) => ps.map((p) => p.textContent));
  const waitText = (index, text) => page.waitForFunction(([root, index, text]) =>
    document.querySelectorAll(`${root} [data-para]`)[index]?.textContent === text, [root, index, text]);
  /** Selects `needle` inside the page (within one text node), or puts the caret at its end with `caret`. */
  const selectText = (needle, caret = false) => page.evaluate(([root, needle, caret]) => {
    const walker = document.createTreeWalker(document.querySelector(root), NodeFilter.SHOW_TEXT);
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      const at = node.data.indexOf(needle);
      if (at < 0) continue;
      document.querySelector(root).focus();
      if (caret) return document.getSelection().setBaseAndExtent(node, at + needle.length, node, at + needle.length);
      return document.getSelection().setBaseAndExtent(node, at, node, at + needle.length);
    }
    throw new Error(`no ${needle}`);
  }, [root, needle, caret]);
  /** The computed style of the span whose text is exactly `text`. */
  const spanStyle = (text) => page.evaluate(([root, text]) => {
    const span = [...document.querySelectorAll(`${root} span`)].find((s) => s.textContent === text);
    if (!span) return null;
    const st = span.style;
    return { size: st.fontSize, color: st.color, background: st.backgroundColor, lines: st.textDecorationLine, weight: st.fontWeight };
  }, [root, text]);
  const undoButton = page.locator('#documents .bar-tools button[aria-label^="Undo"]');
  const redoButton = page.locator('#documents .bar-tools button[aria-label^="Redo"]');
  const inspector = page.locator('#documents .workspace-inspector');
  const swatch = (colour) => page.locator(`.kit-palette .kit-swatch[title="${colour}"]`).click();
  const tableShape = (index = 0) => page.evaluate(([root, index]) => {
    const table = document.querySelectorAll(`${root} .doc-table`)[index];
    return table && [...table.rows].map((r) => [...r.cells].map((c) => `${c.textContent}${c.colSpan > 1 ? `[${c.colSpan}]` : ''}`));
  }, [root, index]);
  return { root, texts, waitText, selectText, spanStyle, undoButton, redoButton, inspector, swatch, tableShape };
}

export async function checkDocumentEditor(page, { app, ready, driver }) {
  const { open, opened, downloadBytes, menu } = driver(page);
  const { root, texts, waitText, selectText, spanStyle, undoButton, redoButton, inspector, swatch, tableShape } = helpers(page);
  await page.goto(app + 'en/documents/');
  await ready(page);
  await open('documents', 'review.docx', readFileSync(fixture));
  await opened('documents', 'review.docx');

  // Tracked changes are shown on the page and listed in the inspector; the page is not editable until reviewed.
  await page.waitForSelector(`${root}[contenteditable="false"]`);
  await page.waitForSelector('#documents .doc-notice:not([hidden]):has-text("Tracked changes: 3")');
  assert.equal(await page.textContent(`${root} .doc-del`), 'forty');
  assert.deepEqual(await page.$$eval(`${root} .doc-ins`, (s) => s.map((x) => x.textContent)), ['fifty', ' and discounts']);
  assert.equal((await spanStyle('Payment is due within thirty days.')).background, 'rgb(255, 255, 0)', 'Word highlight shown');
  await page.click('#documents .doc-notice .text-button');
  await inspector.waitFor();
  const items = inspector.locator('.doc-revision');
  assert.equal(await items.count(), 3);
  assert.deepEqual(await inspector.locator('.doc-revision-kind').allTextContents(), ['Deleted', 'Inserted', 'Inserted']);
  assert.match(await items.first().locator('.doc-revision-meta').textContent(), /^Anna Petrova · /);
  // Show changes off: deletions hidden, insertions plain.
  await inspector.locator('label:has-text("Show changes") input').uncheck();
  assert.equal(await page.locator(`${root} .doc-del`).isVisible(), false);
  await inspector.locator('label:has-text("Show changes") input').check();
  assert.equal(await page.locator(`${root} .doc-del`).isVisible(), true);
  // Typing is refused while there are changes.
  await page.click(`${root} [data-para] >> nth=0`);
  await page.keyboard.type('X');
  assert.equal((await texts())[0], 'Supply agreement');
  // Accept the deletion, reject the second insertion; Undo brings that insertion back, Redo removes it again.
  await items.nth(0).getByRole('button', { name: 'Accept' }).click();
  await waitText(1, 'The supplier delivers fifty units every month.');
  await inspector.locator('.doc-revision', { hasText: 'and discounts' }).getByRole('button', { name: 'Reject' }).click();
  await waitText(3, 'Prices:');
  await undoButton.click();
  await waitText(3, 'Prices and discounts:');
  assert.equal(await inspector.locator('.doc-revision').count(), 2);
  await redoButton.click();
  await waitText(3, 'Prices:');
  // Accept all also turns Track Changes off: the page becomes editable.
  await inspector.getByRole('button', { name: 'Accept all' }).click();
  await page.waitForSelector(`${root}[contenteditable="true"]`);
  assert.ok(await page.locator('#documents .doc-notice').isHidden());
  assert.equal(await page.locator(`${root} .doc-ins, ${root} .doc-del`).count(), 0);
  assert.equal(await inspector.locator('.doc-revision').count(), 0);

  // Find and replace: one match, then all (ignoring case), Undo/Redo.
  await page.click(`${root} [data-para] >> nth=0`);
  await page.keyboard.press('ControlOrMeta+f');
  const bar = page.locator('#documents .doc-find-bar');
  await bar.waitFor();
  await bar.getByRole('searchbox', { name: 'Find' }).fill('units');
  await bar.locator('.find-status:text-is("1 of 1")').waitFor();
  await bar.getByRole('textbox', { name: 'Replace with' }).fill('pallets');
  await bar.getByRole('button', { name: 'Replace', exact: true }).click();
  await waitText(1, 'The supplier delivers fifty pallets every month.');
  await bar.locator('.find-status:text-is("Not found")').waitFor();
  await bar.getByRole('searchbox', { name: 'Find' }).fill('THE');
  // "The supplier" and "by the parties"; counting starts after the caret.
  await bar.locator('.find-status', { hasText: / of 2$/ }).waitFor();
  await bar.getByRole('textbox', { name: 'Replace with' }).fill('the');
  await bar.locator('label:has-text("Match case") input').check();
  await bar.locator('.find-status:text-is("Not found")').waitFor();
  await bar.locator('label:has-text("Match case") input').uncheck();
  await bar.locator('.find-status', { hasText: / of 2$/ }).waitFor();
  await bar.getByRole('button', { name: 'Replace all' }).click();
  await page.waitForSelector('#snackbar:has-text("Replacements: 2")');
  await waitText(1, 'the supplier delivers fifty pallets every month.');
  await undoButton.click();
  await waitText(1, 'The supplier delivers fifty pallets every month.');
  await redoButton.click();
  await waitText(1, 'the supplier delivers fifty pallets every month.');
  await bar.getByRole('button', { name: 'Close' }).click();
  assert.ok(await bar.isHidden());

  // Font size, text colour, highlight and strikethrough on a selection.
  await selectText('agreement');
  await page.click('#documents .size-button');
  await page.locator('.menu .menu-item:has(.menu-label:text-is("24"))').click();
  await page.waitForFunction(([root]) => [...document.querySelectorAll(`${root} span`)].some((s) => s.textContent === 'agreement' && s.style.fontSize === '24pt'), [root]);
  assert.equal(await page.textContent('#documents .size-button .style-label'), '24');
  await selectText('pallets');
  await page.click('#documents .toolbar button[aria-label="Text colour"]');
  await swatch('#d81e35');
  await page.waitForFunction(([root]) => [...document.querySelectorAll(`${root} span`)].some((s) => s.textContent === 'pallets' && s.style.color === 'rgb(216, 30, 53)'), [root]);
  await selectText('fifty');
  await page.click('#documents .toolbar button[aria-label="Highlight"]');
  await swatch('#a7dcbd');
  await page.waitForFunction(([root]) => [...document.querySelectorAll(`${root} span`)].some((s) => s.textContent === 'fifty' && s.style.backgroundColor === 'rgb(167, 220, 189)'), [root]);
  await selectText('Signed');
  await page.click('#documents .toolbar button[aria-label="Strikethrough"]');
  await page.waitForFunction(([root]) => [...document.querySelectorAll(`${root} span`)].some((s) => s.textContent === 'Signed' && s.style.textDecorationLine === 'line-through'), [root]);
  await undoButton.click();
  await page.waitForFunction(([root]) => ![...document.querySelectorAll(`${root} span`)].some((s) => s.style.textDecorationLine === 'line-through'), [root]);
  await redoButton.click();
  await page.waitForFunction(([root]) => [...document.querySelectorAll(`${root} span`)].some((s) => s.textContent === 'Signed' && s.style.textDecorationLine === 'line-through'), [root]);

  // Table cells take typing and Enter; the inspector adds a row and a column and merges a selection.
  assert.deepEqual(await tableShape(), [['Item', 'Price'], ['Bolts', '12']]);
  await selectText('Bolts', true);
  await page.keyboard.type(' M8');
  await page.waitForFunction(([root]) => document.querySelector(`${root} .doc-table`)?.rows[1].cells[0].textContent === 'Bolts M8', [root]);
  const tableSection = inspector.locator('.kit-section:has(.kit-section-header:has-text("Table"))');
  await tableSection.getByRole('button', { name: 'Row below' }).click();
  await page.waitForFunction(([root]) => document.querySelector(`${root} .doc-table`)?.rows.length === 3, [root]);
  await tableSection.getByRole('button', { name: 'Column right' }).click();
  await page.waitForFunction(([root]) => document.querySelector(`${root} .doc-table`)?.rows[0].cells.length === 3, [root]);
  // The column goes to the right of the caret's cell (the first column).
  assert.deepEqual(await tableShape(), [['Item', '', 'Price'], ['Bolts M8', '', '12'], ['', '', '']]);
  // A selection from "Item" into the new empty cell beside it merges the two cells.
  await page.evaluate(([root]) => {
    const cells = document.querySelector(`${root} .doc-table`).rows[0].cells;
    const a = cells[0].querySelector('span').firstChild;
    document.querySelector(root).focus();
    document.getSelection().setBaseAndExtent(a, 0, cells[1].querySelector('[data-para]'), 0);
  }, [root]);
  await tableSection.getByRole('button', { name: 'Merge cells' }).click();
  await page.waitForFunction(([root]) => document.querySelector(`${root} .doc-table`)?.rows[0].cells[0].colSpan === 2, [root]);
  await undoButton.click();
  await page.waitForFunction(([root]) => document.querySelector(`${root} .doc-table`)?.rows[0].cells[0].colSpan === 1, [root]);
  await redoButton.click();
  await page.waitForFunction(([root]) => document.querySelector(`${root} .doc-table`)?.rows[0].cells[0].colSpan === 2, [root]);
  const merged = await tableShape();

  // A new 2 × 2 table after the last paragraph from the toolbar's table menu; the caret goes into its first cell.
  await selectText('parties.', true);
  await page.click('#documents .toolbar button[aria-label="Table"]');
  await page.locator('.menu .menu-item:has(.menu-label:text-is("Insert table"))').click();
  const dialog = page.locator('dialog.doc-table-dialog');
  await dialog.getByRole('textbox', { name: 'Rows' }).fill('2');
  await dialog.getByRole('textbox', { name: 'Columns' }).fill('2');
  await dialog.getByRole('button', { name: 'Insert' }).click();
  await page.waitForFunction(([root]) => document.querySelectorAll(`${root} .doc-table`).length === 2, [root]);
  await page.keyboard.type('Total');
  await page.waitForFunction(([root]) => document.querySelectorAll(`${root} .doc-table`)[1]?.rows[0].cells[0].textContent === 'Total', [root]);

  // A picture from the computer: inserted after the caret's paragraph, selected, resized in the inspector.
  const png = Buffer.from(await page.evaluate(() => {
    const canvas = Object.assign(document.createElement('canvas'), { width: 300, height: 150 });
    const g = canvas.getContext('2d');
    g.fillStyle = '#1659d6';
    g.fillRect(0, 0, 300, 150);
    return canvas.toDataURL('image/png').split(',')[1];
  }), 'base64');
  await selectText('Supply', true);
  await page.setInputFiles('#documents .doc-view input[type="file"]', { name: 'logo.png', mimeType: 'image/png', buffer: png });
  await page.waitForSelector(`${root} .doc-image.selected img[alt="logo"]`);
  const pictureSection = inspector.locator('.kit-section:has(.kit-section-header:has-text("Picture"))');
  const width = pictureSection.getByRole('textbox', { name: 'Width' });
  assert.equal(await width.inputValue(), '300');
  await width.fill('120');
  await width.press('Enter');
  await page.waitForFunction(([root]) => document.querySelector(`${root} .doc-image img[alt="logo"]`)?.style.width === '120px', [root]);
  await undoButton.click();
  await page.waitForFunction(([root]) => document.querySelector(`${root} .doc-image img[alt="logo"]`)?.style.width === '300px', [root]);
  await redoButton.click();
  await page.waitForFunction(([root]) => document.querySelector(`${root} .doc-image img[alt="logo"]`)?.style.width === '120px', [root]);

  // A signature from the shared marks dialog, at its suggested size.
  await selectText('parties.', true);
  await page.click('#documents .toolbar button[aria-label="Signature or stamp"]');
  const marks = page.locator('dialog.marks-dialog');
  await marks.getByRole('radio', { name: 'Handwritten signature' }).click();
  await marks.locator('input[placeholder="Your name"]').fill('Anna Petrova');
  await marks.locator('.marks-tile img').first().waitFor();
  await marks.locator('.marks-tile').first().click();
  await marks.locator('label.marks-keep input').uncheck();
  await marks.getByRole('button', { name: 'Insert' }).click();
  await page.waitForFunction(([root]) => document.querySelectorAll(`${root} .doc-image`).length === 2, [root]);
  const order = await page.$$eval(`${root} > *`, (nodes) => nodes.map((n) => n.className || n.tagName.toLowerCase()));
  assert.deepEqual(order.filter((c) => c !== 'p'), ['doc-image', 'doc-table', 'doc-image selected', 'doc-table'],
    'picture after the first paragraph, signature after the last paragraph, before the new table');

  // Page setup: A5 landscape with a 10 mm top margin.
  await menu('documents', ['Format', 'Page setup…']);
  const pageSection = inspector.locator('.doc-page-section');
  await pageSection.getByRole('button', { name: 'Paper' }).click();
  await page.locator('.menu .menu-item:has(.menu-label:text-is("A5"))').click();
  await page.waitForFunction(() => document.querySelector('#documents .page-wrap').style.width === '148mm');
  await pageSection.getByRole('radio', { name: 'Landscape' }).click();
  await page.waitForFunction(() => document.querySelector('#documents .page-wrap').style.width === '210mm');
  const top = pageSection.getByRole('textbox', { name: 'Top' });
  await top.fill('10');
  await top.press('Enter');
  await page.waitForFunction(() => document.querySelector('#documents .doc-page').style.getPropertyValue('--page-padding').startsWith('10mm'));
  await undoButton.click();
  await page.waitForFunction(() => document.querySelector('#documents .doc-page').style.getPropertyValue('--page-padding').startsWith('25.4mm'));
  await redoButton.click();
  await page.waitForFunction(() => document.querySelector('#documents .doc-page').style.getPropertyValue('--page-padding').startsWith('10mm'));

  // Downloaded and reopened: every change is in the Word file.
  const saved = await downloadBytes(() => fileSave(page, 'documents'));
  assert.equal(saved.name, 'review.docx');
  await open('documents', 'reviewed.docx', saved.bytes);
  await opened('documents', 'reviewed.docx');
  await page.waitForSelector(`${root}[contenteditable="true"]`);
  assert.ok(await page.locator('#documents .doc-notice').isHidden(), 'no changes left to review');
  const reopened = await texts();
  assert.equal(reopened[0], 'Supply agreement');
  assert.equal(reopened[1], 'the supplier delivers fifty pallets every month.');
  assert.equal(reopened[3], 'Prices:');
  assert.equal((await spanStyle('agreement')).size, '24pt');
  assert.equal((await spanStyle('pallets')).color, 'rgb(216, 30, 53)');
  assert.equal((await spanStyle('fifty')).background, 'rgb(167, 220, 189)');
  assert.equal((await spanStyle('Payment is due within thirty days.')).background, 'rgb(255, 255, 0)');
  assert.equal((await spanStyle('Signed')).lines, 'line-through');
  assert.deepEqual(await tableShape(0), merged);
  assert.deepEqual(await tableShape(1), [['Total', ''], ['', '']]);
  assert.equal(await page.locator(`${root} .doc-image`).count(), 2);
  assert.equal(await page.locator(`${root} .doc-image img[alt="logo"]`).evaluate((img) => img.style.width), '120px');
  assert.equal(await page.evaluate(() => document.querySelector('#documents .page-wrap').style.width), '210mm');
  assert.match(await page.evaluate(() => document.querySelector('#documents .doc-page').style.getPropertyValue('--page-padding')), /^10mm 25\.4mm 25\.4mm 25\.4mm$/);
}

// Standalone: node test/documents-ui.mjs [--dir dist]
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
  const driver = (page) => ({
    open: (section, file, buffer) => page.setInputFiles(`#file-input-${section}`, { name: file, mimeType: 'application/octet-stream', buffer }),
    opened: (section, file) => page.waitForFunction(([section, file]) => {
      const editor = document.querySelector(`#${section} .editor:not([hidden])`);
      return editor && editor.querySelector('.file-name')?.value === file.slice(0, file.lastIndexOf('.'))
        && !editor.querySelector('.editor-body > .loading') && editor.querySelector('.doc-page');
    }, [section, file]),
    downloadBytes: async (click) => {
      const [d] = await Promise.all([page.waitForEvent('download'), click()]);
      return { name: d.suggestedFilename(), bytes: readFileSync(await d.path()) };
    },
    menu: async (section, path) => {
      await page.click(`#${section} .menubar-item:text-is("${path[0]}")`);
      for (const label of path.slice(1)) await page.locator(`.menu .menu-item:has(.menu-label:text-is("${label}"))`).last().click();
    },
  });
  const context = await browser.newContext({ acceptDownloads: true, viewport: { width: 1440, height: 900 } });
  await context.addInitScript(withoutFilePickers);
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
  let failed = false;
  try {
    await checkDocumentEditor(page, { app, ready, driver });
    assert.deepEqual(errors, []);
    console.log('ok   documents editor');
  } catch (error) {
    failed = true;
    console.log(`FAIL documents editor\n${error.stack}`);
    console.log('snackbar:', await page.textContent('#snackbar').catch(() => ''), 'errors:', errors);
    await page.screenshot({ path: join(process.env.TMPDIR ?? '/tmp', 'documents-editor.png'), fullPage: false }).catch(() => {});
  }
  await context.close();
  await browser.close();
  await server.close();
  process.exit(failed ? 1 : 0);
}
