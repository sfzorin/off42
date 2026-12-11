import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { init } from '@embedpdf/pdfium';
import { withoutFilePickers } from './frame.mjs';

export async function pdfText(bytes, inspectPage) {
  const engine = await init({ wasmBinary: readFileSync(new URL(import.meta.resolve('@embedpdf/pdfium/pdfium.wasm'))) });
  engine.PDFiumExt_Init();
  const heap = engine.pdfium;
  const buffer = heap.wasmExports.malloc(bytes.length);
  heap.HEAPU8.set(bytes, buffer);
  const doc = engine.FPDF_LoadMemDocument(buffer, bytes.length, '');
  assert.ok(doc);
  const pages = [];
  try {
    for (let i = 0; i < engine.FPDF_GetPageCount(doc); i++) {
      const page = engine.FPDF_LoadPage(doc, i);
      inspectPage?.(engine, page);
      const text = engine.FPDFText_LoadPage(page);
      let line = '';
      for (let c = 0; c < engine.FPDFText_CountChars(text); c++) line += String.fromCodePoint(engine.FPDFText_GetUnicode(text, c));
      pages.push(line);
      engine.FPDFText_ClosePage(text);
      engine.FPDF_ClosePage(page);
    }
  } finally {
    engine.FPDF_CloseDocument(doc);
    heap.wasmExports.free(buffer);
    engine.FPDF_DestroyLibrary();
  }
  return pages;
}

export async function fullSheetPrint(page) {
  const row = (a, cv = '', cw = '') => [a, ...Array(98).fill(''), cv, cw].join(',');
  const lines = Array.from({ length: 1001 }, (_, i) => String(i + 1));
  lines[0] = row('FIRST', 'COL100', 'COL101');
  lines[999] = row('ROW1000');
  lines[1000] = row('ROW1001', '', 'CORNER101');
  await page.setInputFiles('#file-input-spreadsheets', { name: 'wide.csv', mimeType: 'text/csv', buffer: Buffer.from(lines.join('\n')) });
  await page.locator('#spreadsheets td[data-ref="A1000"]').waitFor({ state: 'attached' });
  await page.evaluate(() => { window.print = () => { window.printRequested = true; }; });
  await page.keyboard.press('ControlOrMeta+p');
  await page.waitForFunction(() => window.printRequested);
  await page.emulateMedia({ media: 'print' });
  const pdf = await page.pdf({ format: 'A4' });
  await page.emulateMedia({ media: 'screen' });
  const pages = await pdfText(pdf);
  assert.ok(pages.length > 1);
  const printed = pages.join('\n').replace(/\s/g, '');
  for (const marker of ['FIRST', 'ROW1000', 'ROW1001', 'COL100', 'COL101', 'CORNER101']) {
    assert.ok(printed.includes(marker), `Missing ${marker} in the generated PDF`);
  }
  await page.evaluate(() => window.dispatchEvent(new Event('afterprint')));
}

export async function printWorkbookLayout(page) {
  const fixture = name => readFileSync(new URL('../../docs/audit-2026-12-02-print/' + name + '.xlsx', import.meta.url));
  async function open(name) {
    await page.setInputFiles('#file-input-spreadsheets', { name: name + '.xlsx', mimeType: 'application/octet-stream', buffer: fixture(name) });
  }
  async function print() {
    await page.evaluate(() => { window.printRequested = false; window.print = () => { window.printRequested = true; }; });
    await page.keyboard.press('ControlOrMeta+p');
    await page.waitForFunction(() => window.printRequested);
    await page.emulateMedia({ media: 'print' });
    const bytes = await page.pdf({ preferCSSPageSize: true, printBackground: true });
    await page.emulateMedia({ media: 'screen' });
    await page.evaluate(() => window.dispatchEvent(new Event('afterprint')));
    return bytes;
  }
  await open('combined');
  const grid = page.locator('#spreadsheets .grid-scroll');
  await grid.getByText('Outside subtotal', { exact: true }).waitFor();
  assert.doesNotMatch(await grid.textContent(), /Internal row|Internal column|Private detail/);
  assert.equal(await grid.locator('td[data-ref="A3"], td[data-ref="C2"]').count(), 0);
  await grid.locator('td[data-ref="B2"]').click();
  await page.keyboard.press('ArrowDown');
  assert.equal(await page.locator('#spreadsheets .namebox').textContent(), 'B4');
  await page.keyboard.press('ArrowRight');
  assert.equal(await page.locator('#spreadsheets .namebox').textContent(), 'D4');
  const pdf = await pdfText(await print());
  assert.equal(pdf.length, 1);
  assert.match(pdf[0], /Public total/); assert.match(pdf[0], /42/);
  assert.doesNotMatch(pdf[0], /Internal|Private|Outside|999|Merged title/);

  // Paste into B2:D4 across a hidden row and column, then read the actual downloaded workbook.
  await grid.locator('td[data-ref="B2"]').click();
  await grid.evaluate(el => {
    const clipboardData = new DataTransfer();
    clipboardData.setData('text/plain', 'V1\tV2\nV3\tV4');
    el.dispatchEvent(new ClipboardEvent('paste', { clipboardData, bubbles: true, cancelable: true }));
  });
  await grid.getByText('V4', { exact: true }).waitFor();
  assert.equal(await grid.locator('td[data-ref="D4"]').textContent(), 'V4');
  const [download] = await Promise.all([page.waitForEvent('download'), page.keyboard.press('ControlOrMeta+s')]);
  const engine = await import('../src/wasm/off42_wasm.js');
  engine.initSync({ module: readFileSync(new URL('../src/wasm/off42_wasm_bg.wasm', import.meta.url)) });
  const csv = new TextDecoder().decode(engine.spreadsheetValuesCsv(readFileSync(await download.path()), 'xlsx', 0));
  assert.match(csv, /Public total,V1,Internal column,V2/);
  assert.match(csv, /Internal row,86,Private detail/);
  assert.match(csv, /Outside subtotal,V3,Out of scope,V4/);

  await open('illustrated');
  await grid.getByText('Revenue', { exact: true }).waitFor();
  // The displayed series must use the current edited cells.
  await grid.locator('td[data-ref="B3"]').dblclick();
  await grid.locator('.cell-editor').fill('120');
  await page.keyboard.press('Enter');
  await grid.getByText('120', { exact:true }).waitFor();
  let stamp = 0, bars = 0;
  function inspect(engine, p) {
    const width = Math.round(engine.FPDF_GetPageWidth(p)), height = Math.round(engine.FPDF_GetPageHeight(p));
    const bitmap = engine.FPDFBitmap_Create(width, height, 1);
    try {
      engine.FPDFBitmap_FillRect(bitmap, 0, 0, width, height, 0xffffffff);
      engine.FPDF_RenderPageBitmap(bitmap, p, 0, 0, width, height, 0, 0x11);
      const pixels = engine.pdfium.HEAPU8, start = engine.FPDFBitmap_GetBuffer(bitmap);
      for (let i = start; i < start + 4 * width * height; i += 4) {
        const [r,g,b] = pixels.subarray(i,i+3);
        if (Math.abs(r-18)<4 && Math.abs(g-71)<4 && Math.abs(b-129)<4) stamp++;
        if (Math.abs(r-68)<4 && Math.abs(g-114)<4 && Math.abs(b-196)<4) bars++;
      }
    } finally { engine.FPDFBitmap_Destroy(bitmap); }
  }
  const illustrated = (await pdfText(await print(), inspect)).join(' ');
  for (const marker of ['Quarterly income','Jan','Feb','120']) assert.ok(illustrated.includes(marker), marker);
  assert.ok(stamp > 500, 'the PDF contains the stamp pixels');
  assert.ok(bars > 500, 'the PDF contains coloured chart bars');

  await page.setInputFiles('#file-input-spreadsheets', { name: 'radar-chart.xlsx', mimeType: 'application/octet-stream',
    buffer: readFileSync(new URL('./fixtures/radar-chart.xlsx', import.meta.url)) });
  await page.locator('#confirm-ok').click();
  await grid.getByText('Amount', { exact: true }).waitFor();
  await page.evaluate(() => { window.printRequested = false; });
  await page.keyboard.press('ControlOrMeta+p');
  await page.locator('#snackbar').getByText(/cannot print chart type radarChart/i).waitFor();
  assert.equal(await page.evaluate(() => window.printRequested), false);
  assert.match(await grid.textContent(), /Amount/);

}

export async function documentComposition(page) {
  const document = Array.from({ length: 1000 }, (_, i) => `Paragraph ${i}`).join('\n\n');
  await page.setInputFiles('#file-input-documents', { name: 'long.md', mimeType: 'text/markdown', buffer: Buffer.from(document) });
  // Markdown opens in the markup editor: its blocks are the paragraphs.
  const paragraphs = page.locator('#documents .doc-page :is([data-para], .md-block)');
  await paragraphs.last().click();
  await page.keyboard.press('End');
  await paragraphs.evaluateAll(nodes => { window.previousParagraphs = nodes.slice(0, -1); });
  const session = await page.context().newCDPSession(page);
  await session.send('Input.imeSetComposition', { text: 'に', selectionStart: 1, selectionEnd: 1 });
  await session.send('Input.imeSetComposition', { text: '日本', selectionStart: 2, selectionEnd: 2 });
  await session.send('Input.insertText', { text: '日本' });
  await page.waitForFunction(() => document.querySelector('#documents .save-state')?.textContent === 'Edited');
  assert.equal(await paragraphs.last().textContent(), 'Paragraph 999日本');
  await page.keyboard.press('ControlOrMeta+z');
  await page.waitForFunction(() => document.querySelector('#documents .doc-page > :last-child')?.textContent === 'Paragraph 999');
  const unchanged = await paragraphs.evaluateAll(nodes => window.previousParagraphs.filter((node, i) => node === nodes[i]).length);
  assert.equal(unchanged, 999);
  await session.detach();
}

export async function pickBeforeEngine(browser, app) {
  const context = await browser.newContext();
  await context.addInitScript(withoutFilePickers);
  const page = await context.newPage();
  let fail;
  const hold = new Promise(resolve => { fail = resolve; });
  await context.route(/off42_wasm_bg-.*\.wasm$/, async route => {
    await hold;
    await route.fulfill({ status: 503, body: 'Temporarily unavailable' });
  });
  try {
    await page.goto(app + 'en/documents/');
    const pick = page.waitForEvent('filechooser');
    await page.click('#documents .home-open');
    await (await pick).setFiles({ name: 'early.txt', mimeType: 'text/plain', buffer: Buffer.from('Selected before download') });
    await page.locator('#documents .editor-body .loading').waitFor();
    assert.equal(await page.locator('body').getAttribute('data-ready'), null);
    fail();
    await page.waitForSelector('#splash.failed button');
    await context.unrouteAll({ behavior: 'wait' });
    await page.click('#splash.failed button');
    // A .txt file opens in the text editor: its coloured lines hold the text.
    await page.waitForSelector('#documents .code-lines:has-text("Selected before download")');
  } finally {
    fail();
    await context.close();
  }
}
