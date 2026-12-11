// Helpers for the shared editor frame (DESIGN.md, "Web: editor frame"): one toolbar row with the menus after the
// title, no Download pill (File ▸ Save/Download), file state in the status bar.

/** Hides the File System Access pickers so Chromium behaves like Safari/Firefox: saving downloads a copy. The
 * save-in-place scenarios install their own mock pickers instead. */
export const withoutFilePickers = () => {
  for (const name of ['showOpenFilePicker', 'showSaveFilePicker', 'showDirectoryPicker']) {
    // A scenario that mocks the pickers (frame-ui.mjs) defines them non-configurable; leave those in place.
    try { delete window[name]; Object.defineProperty(window, name, { value: undefined, configurable: true }); } catch { /* mocked */ }
  }
};

/** File ▸ Save (or Download) through the editor's menu bar. */
export async function fileSave(page, section) {
  await page.locator(`#${section} .menubar-item`).first().click();
  await page.locator('.menu [data-action="download"]').last().click();
}

/** File ▸ Save As…: picks the format whose label is `label` (or "label (.ext)") and saves (a download in tests). */
export async function saveAsFormat(page, section, label) {
  await page.locator(`#${section} .menubar-item`).first().click();
  await page.locator('.menu [data-action="save_as"]').last().click();
  const select = page.locator('dialog.save-as-dialog[open] select.save-as-format');
  await select.waitFor();
  const value = await select.evaluate((node, label) => [...node.options]
    .find((o) => o.textContent === label || o.textContent.startsWith(`${label} (.`))?.value, label);
  if (value === undefined) throw new Error(`Save As has no format "${label}": ${await select.locator('option').allTextContents()}`);
  await select.selectOption(value);
  await page.click('dialog.save-as-dialog[open] button[type="submit"]');
}
