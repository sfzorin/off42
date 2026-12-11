import assert from 'node:assert/strict';
import { withoutFilePickers } from './frame.mjs';
import { readFile } from 'node:fs/promises';

export async function checkDocumentSaveQueue(existingPage) {
  const page = await existingPage.context().browser().newPage({ locale: 'en-US', viewport: { width: 1280, height: 800 } });
  await page.addInitScript(withoutFilePickers);
  // Markdown opens in the markup editor (.md-block), Word files in the rich editor ([data-para]).
  const first = page.locator('#documents .doc-page :is([data-para], .md-block)').first();
  const input = page.locator('#file-input-documents');
  async function append(text) {
    await first.click();
    await first.evaluate(paragraph => {
      const selection = document.getSelection();
      selection.selectAllChildren(paragraph);
      selection.collapseToEnd();
    });
    await page.keyboard.type(text, { delay: 1 });
  }
  async function open(name, buffer) {
    await input.setInputFiles({ name, mimeType: 'application/octet-stream', buffer });
    await page.waitForFunction(stem => document.querySelector('#documents .file-name')?.value === stem, name.replace(/\.[^.]+$/, ''));
    await page.locator('#documents .format-badge:text-is(".' + name.split('.').pop() + '")').waitFor();
    await page.locator('#documents .doc-page').waitFor();
  }
  async function download(action) {
    const [file] = await Promise.all([page.waitForEvent('download'), action()]);
    return readFile(await file.path());
  }
  const quickSave = () => page.keyboard.press('ControlOrMeta+s');
  const baseline = 'Original paragraph 0';
  const marker = 'RACE-WRITTEN-COMPLETE';
  try {
    await page.goto(new URL('/app/en/documents/', existingPage.url()).href);
    await page.locator('body[data-ready]').waitFor();
    const paragraphs = Array.from({ length: 1000 }, (_, i) => 'Original paragraph ' + i);
    await open('queue.md', Buffer.from(paragraphs.join('\n\n')));
    await append(marker);
    const md = await download(quickSave);
    await open('first-download.md', md);
    assert.equal(await first.innerText(), baseline + marker);

    const docx = await download(async () => {
      await page.locator('#documents .menubar-item').getByText('File', { exact: true }).click();
      await page.locator('.menu .menu-item').getByText('Save As…', { exact: true }).click();
      await page.locator('dialog.save-as-dialog select').selectOption('docx');
      await page.locator('dialog.save-as-dialog button[type="submit"]').click();
    });
    await open('queue.docx', docx);
    await append('SECOND-MARKER');
    const saved = await download(quickSave);
    await open('first-download.docx', saved);
    assert.equal(await first.innerText(), baseline + marker + 'SECOND-MARKER');

    await append('KEEP-THIS');
    await input.setInputFiles({ name: 'other.md', mimeType: 'text/markdown', buffer: Buffer.from('Other file') });
    await page.locator('#confirm[open]').waitFor();
    await page.locator('#confirm-cancel').click();
    assert.match(await first.innerText(), /KEEP-THIS$/);

    // Opening another file while Download is still pending must let the accepted input reach the saved copy.
    await append('BEFORE-SWITCH');
    const switching = page.waitForEvent('download');
    await quickSave();
    await open('other.md', Buffer.from('Other file'));
    assert.equal(await first.innerText(), 'Other file');
    await open('before-switch.docx', await readFile(await (await switching).path()));
    assert.equal(await first.innerText(), baseline + marker + 'SECOND-MARKERKEEP-THISBEFORE-SWITCH');
  } finally {
    await page.close();
  }
}
