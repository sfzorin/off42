// Images editor (apps/images.ts) scenarios for test/ui.mjs: every operation through its real control (toolbar,
// inspector, dialogs, pointer gestures on the canvas), the engine's pixels read back from the canvas, the complete
// Undo/Redo chain, and downloads reopened through the engine. Run by ui.mjs; `node test/images-ui.mjs` runs only
// these steps against dist/ (after `npm run build`).
import assert from 'node:assert/strict';

const W = 200, H = 100;
const RED = [220, 30, 30, 255], BLUE = [30, 60, 220, 255];

/** A 200×100 PNG: red left half, blue right half. */
async function fixture(page) {
  const base64 = await page.evaluate(([w, h, red, blue]) => {
    const canvas = document.createElement('canvas');
    canvas.width = w; canvas.height = h;
    const g = canvas.getContext('2d');
    g.fillStyle = `rgb(${red.slice(0, 3)})`; g.fillRect(0, 0, w / 2, h);
    g.fillStyle = `rgb(${blue.slice(0, 3)})`; g.fillRect(w / 2, 0, w / 2, h);
    return canvas.toDataURL('image/png').split(',')[1];
  }, [W, H, RED, BLUE]);
  return Buffer.from(base64, 'base64');
}

function helpers(page) {
  const canvas = page.locator('#images canvas.image-canvas');
  /** Waits for the dimensions label, then returns pixel readers over the shown (engine) pixels. */
  const shown = async (size) => {
    if (size) await page.waitForSelector(`#images .image-dimensions:text-is("${size}")`);
    return canvas.evaluate((c) => ({ w: c.width, h: c.height, data: [...c.getContext('2d').getImageData(0, 0, c.width, c.height).data] }));
  };
  const at = (shot, x, y) => shot.data.slice((y * shot.w + x) * 4, (y * shot.w + x) * 4 + 4);
  /** Client coordinates of an image pixel. */
  const client = async (x, y) => {
    const box = await canvas.boundingBox();
    const size = await canvas.evaluate((c) => [c.width, c.height]);
    return { x: box.x + ((x + 0.5) * box.width) / size[0], y: box.y + ((y + 0.5) * box.height) / size[1] };
  };
  const drag = async (from, to, steps = 8) => {
    const a = await client(...from), b = await client(...to);
    await page.mouse.move(a.x, a.y);
    await page.mouse.down();
    await page.mouse.move(b.x, b.y, { steps });
    await page.mouse.up();
  };
  const history = () => page.evaluate(() => ({
    undo: !document.querySelector('#images .tool[aria-label="Undo"]').disabled,
    redo: !document.querySelector('#images .tool[aria-label="Redo"]').disabled,
  }));
  /** Waits until the engine round trip of the last gesture has drawn (the Undo button follows the engine state). */
  const steps = async (undo, redo) => page.waitForFunction(([u, r]) =>
    !document.querySelector('#images .tool[aria-label="Undo"]').disabled === u
    && !document.querySelector('#images .tool[aria-label="Redo"]').disabled === r, [undo, redo]);
  const toolButton = (id) => page.locator(`#images .tool[data-tool="${id}"]`);
  const close = (a, b, d = 12) => a.every((v, i) => Math.abs(v - b[i]) <= d);
  return { canvas, shown, at, client, drag, history, steps, toolButton, close };
}

export async function checkImageEditor(page, { app, ready, driver }) {
  const { open, opened, downloadBytes, menu } = driver(page);
  const { canvas, shown, at, client, drag, history, steps, toolButton, close } = helpers(page);
  await page.goto(app + 'en/images/');
  await ready(page);
  const png = await fixture(page);
  await open('images', 'halves.png', png);
  await opened('images', 'halves.png');
  let shot = await shown('200 × 100');
  assert.ok(close(at(shot, 10, 10), RED) && close(at(shot, 190, 90), BLUE), 'the engine pixels are shown');
  assert.deepEqual(await history(), { undo: false, redo: false });
  // The filmstrip stays closed with one picture; the inspector shows the file.
  assert.equal(await page.locator('#images .workspace.with-sidebar').count(), 0);
  await page.waitForSelector('#images .image-info dd:text-is("200 × 100 px")');

  // Zoom: fit by default, toolbar +/−, Ctrl+wheel around the pointer, menu "Actual size", double-click toggles.
  assert.match(await page.textContent('#images .zoom-label'), /^Fit/);
  await page.click('#images .tool[aria-label="Zoom in"]');
  await page.waitForFunction(() => !document.querySelector('#images .zoom-label').textContent.startsWith('Fit'));
  await menu('images', ['View', 'Actual size']);
  await page.waitForSelector('#images .zoom-label:text-is("100%")');
  assert.equal(Math.round((await canvas.boundingBox()).width), 200);
  const mid = await client(100, 50);
  await page.mouse.move(mid.x, mid.y);
  await page.keyboard.down('Control');
  await page.mouse.wheel(0, -300);
  await page.keyboard.up('Control');
  await page.waitForFunction(() => document.querySelector('#images .zoom-label').textContent !== '100%');
  assert.ok((await canvas.boundingBox()).width > 300, 'Ctrl+wheel zooms in');
  await page.locator('#images .image-overlay').dblclick();
  await page.waitForFunction(() => document.querySelector('#images .zoom-label').textContent.startsWith('Fit'));

  // Crop: the frame with handles, aspect preset 1:1, numeric fields, Apply; one Undo step.
  await toolButton('crop').click();
  await page.waitForSelector('#images .image-layer[data-kind="crop"] .kit-box.selected');
  assert.equal(await page.locator('#images .image-layer .kit-handle.se').isVisible(), true);
  const before = await page.inputValue('#images .kit-section:has(.image-aspects) .kit-number-field:has(.kit-number-label:text-is("W")) input');
  const corner = await page.locator('#images .image-layer .kit-handle.se').boundingBox();
  await page.mouse.move(corner.x + corner.width / 2, corner.y + corner.height / 2);
  await page.mouse.down();
  await page.mouse.move(corner.x - 40, corner.y - 20, { steps: 5 });
  await page.mouse.up();
  const after = await page.inputValue('#images .kit-section:has(.image-aspects) .kit-number-field:has(.kit-number-label:text-is("W")) input');
  assert.ok(Number(after) < Number(before), `dragging the corner handle shrinks the frame (${before} → ${after})`);
  await page.selectOption('#images .image-aspects', '1:1');
  const field = (label) => page.locator(`#images .kit-section:has(.image-aspects) .kit-number-field:has(.kit-number-label:text-is("${label}")) input`);
  for (const [label, value] of [['X', '70'], ['Y', '10'], ['W', '60']]) {
    await field(label).fill(value);
    await field(label).press('Enter');
  }
  assert.equal(await field('H').inputValue(), '60', '1:1 keeps the frame square');
  await page.click('#images .image-pending .image-apply');
  shot = await shown('60 × 60');
  assert.ok(close(at(shot, 5, 5), RED) && close(at(shot, 55, 55), BLUE), 'crop keeps the chosen region');
  assert.deepEqual(await history(), { undo: true, redo: false });
  await page.click('#images .tool[aria-label="Undo"]');
  await shown('200 × 100');
  await page.click('#images .tool[aria-label="Redo"]');
  await shown('60 × 60');
  await page.click('#images .tool[aria-label="Undo"]');
  await shown('200 × 100');

  // Resize: percent, proportions kept, resampling choice.
  await page.click('#images .tool[aria-label="Resize"]');
  const dialog = page.locator('dialog.image-resize');
  await dialog.locator('[role="radio"][aria-label="%"]').click();
  await dialog.locator('.kit-number-field:has(.kit-number-label:text-is("W")) input').fill('200');
  await dialog.locator('.kit-number-field:has(.kit-number-label:text-is("W")) input').press('Enter');
  assert.equal(await dialog.locator('.image-resize-result').textContent(), '400 × 200 px');
  await dialog.locator('select').selectOption('nearest');
  await dialog.locator('.pill-button').click();
  shot = await shown('400 × 200');
  assert.ok(close(at(shot, 10, 10), RED, 0) && close(at(shot, 390, 190), BLUE, 0), 'nearest-neighbour keeps exact colours');

  // Adjust colour: the slider previews without a history step; Reset restores; Apply makes one step.
  const brightness = page.locator('#images .image-adjust input[type="range"][aria-label="Brightness"]');
  await brightness.evaluate((input) => { input.value = '120'; input.dispatchEvent(new Event('input')); });
  await page.waitForFunction(() => {
    const c = document.querySelector('#images canvas.image-canvas');
    return c.getContext('2d').getImageData(380, 180, 1, 1).data[1] > 100;
  });
  assert.deepEqual(await history(), { undo: true, redo: false }, 'the live preview adds no step');
  await page.click('#images .image-reset');
  await page.waitForFunction(() => document.querySelector('#images canvas.image-canvas').getContext('2d').getImageData(380, 180, 1, 1).data[1] < 80);
  await brightness.evaluate((input) => { input.value = '60'; input.dispatchEvent(new Event('input')); input.dispatchEvent(new Event('change')); });
  await page.click('#images .image-adjust-apply');
  await page.waitForFunction(() => document.querySelector('#images .image-reset').disabled);
  shot = await shown('400 × 200');
  assert.ok(at(shot, 390, 190)[1] > 100 && at(shot, 10, 10)[1] > 80, 'brightness applied to the image');
  const adjusted = at(shot, 390, 190);

  // Markup tools: each gesture is drawn into the image as one step.
  const draws = [
    ['pen', [20, 20], [120, 20]],
    ['line', [20, 60], [120, 60]],
    ['arrow', [20, 100], [120, 100]],
    ['rect', [150, 30], [250, 90]],
    ['ellipse', [150, 110], [250, 170]],
    ['highlighter', [270, 40], [370, 40]],
  ];
  for (const [id, from, to] of draws) {
    const was = await shown();
    await toolButton(id).click();
    await drag(from, to);
    await page.waitForFunction((prev) => {
      const c = document.querySelector('#images canvas.image-canvas');
      return [...c.getContext('2d').getImageData(0, 0, c.width, c.height).data].some((v, i) => v !== prev[i]);
    }, was.data);
  }
  shot = await shown();
  const ink = [216, 30, 53];
  assert.ok(close(at(shot, 70, 20), [...ink, 255], 40), `pen draws in the chosen colour: ${at(shot, 70, 20)}`);
  assert.ok(close(at(shot, 70, 60), [...ink, 255], 40), 'line');
  assert.ok(close(at(shot, 150, 60), [...ink, 255], 40), 'rectangle edge');
  assert.ok(close(at(shot, 220, 60), adjusted, 2), 'the rectangle is not filled');
  const highlight = at(shot, 320, 40);
  assert.ok(highlight[0] > adjusted[0] && highlight[2] < adjusted[2] + 5, `highlighter tints, it does not cover: ${highlight}`);
  // Text: click, type, Enter.
  await toolButton('text').click();
  const spot = await client(280, 120);
  await page.mouse.click(spot.x, spot.y);
  await page.keyboard.type('Hi');
  await page.keyboard.press('Enter');
  await page.waitForFunction(() => !document.querySelector('#images .image-text-box'));
  await page.waitForFunction(() => {
    const d = document.querySelector('#images canvas.image-canvas').getContext('2d').getImageData(280, 120, 60, 50).data;
    for (let i = 0; i < d.length; i += 4) if (d[i] > 150 && d[i + 2] < 120) return true;
    return false;
  });
  // Eraser: transparent pixels.
  await toolButton('eraser').click();
  await drag([300, 180], [380, 180]);
  await page.waitForFunction(() => document.querySelector('#images canvas.image-canvas').getContext('2d').getImageData(340, 180, 1, 1).data[3] === 0);

  // Signature from the shared marks dialog, placed with the object frame, then drawn into the image.
  await page.click('#images .tool[aria-label="Signature or stamp"]');
  const marks = page.locator('dialog.marks-dialog');
  await marks.getByRole('radio', { name: 'Handwritten signature' }).click();
  await marks.locator('input[placeholder="Your name"]').fill('Ada Lovelace');
  await marks.locator('.marks-tile img').first().waitFor();
  await marks.locator('.marks-tile').first().click();
  await marks.locator('label.marks-keep input').uncheck();
  await marks.getByRole('button', { name: 'Insert' }).click();
  await page.waitForSelector('#images .image-layer[data-kind="mark"] .image-mark-art');
  const art = await page.locator('#images .image-layer .kit-box.selected').boundingBox();
  await page.mouse.move(art.x + art.width / 2, art.y + art.height / 2);
  await page.mouse.down();
  await page.mouse.move(art.x + art.width / 2 - 30, art.y + art.height / 2 - 20, { steps: 4 });
  await page.mouse.up();
  const marked = await shown();
  await page.click('#images .image-pending .image-apply');
  await page.waitForFunction((prev) => {
    const c = document.querySelector('#images canvas.image-canvas');
    return [...c.getContext('2d').getImageData(0, 0, c.width, c.height).data].some((v, i) => v !== prev[i]);
  }, marked.data);
  const signed = await shown();

  // The whole chain undoes step by step to the original and redoes to the signed image.
  const chain = 1 + 1 + draws.length + 1 + 1 + 1; // resize, adjust, draws, text, eraser, signature
  for (let i = 0; i < chain; i++) {
    const was = await history();
    assert.ok(was.undo, `undo step ${i + 1} of ${chain} is available`);
    await page.click('#images .tool[aria-label="Undo"]');
    await page.waitForFunction(() => !document.querySelector('#images .tool[aria-label="Redo"]').disabled);
  }
  await steps(false, true); // the crop undone earlier left the history when Resize was applied
  shot = await shown('200 × 100');
  assert.deepEqual(at(shot, 10, 10), at(await fixtureShot(page, png), 10, 10));
  for (let i = 0; i < chain; i++) await page.click('#images .tool[aria-label="Redo"]');
  await steps(true, false);
  shot = await shown('400 × 200');
  assert.deepEqual(shot.data, signed.data, 'Redo restores every step exactly');

  // Downloads: PNG keeps the exact pixels; JPEG asks for the quality; WebP is lossless.
  const saved = await downloadBytes(() => page.click('#images .download-pill'));
  assert.equal(saved.name, 'halves.png');
  await page.waitForSelector('#images .save-state:text-is("Saved")');
  const jpegLow = await downloadBytes(async () => {
    await menu('images', ['File', 'Download as', 'JPEG']);
    const quality = page.locator('dialog.image-quality');
    await quality.locator('input[type="range"]').evaluate((input) => { input.value = '20'; input.dispatchEvent(new Event('input')); input.dispatchEvent(new Event('change')); });
    await quality.locator('.pill-button').click();
  });
  const jpegHigh = await downloadBytes(async () => {
    await menu('images', ['File', 'Download as', 'JPEG']);
    await page.locator('dialog.image-quality .pill-button').click();
  });
  assert.ok(jpegLow.bytes[0] === 0xff && jpegLow.bytes.length < jpegHigh.bytes.length, `quality 20 (${jpegLow.bytes.length} B) < 90 (${jpegHigh.bytes.length} B)`);
  await open('images', saved.name, saved.bytes);
  await opened('images', saved.name);
  shot = await shown('400 × 200');
  assert.deepEqual(shot.data, signed.data, 'the reopened PNG has every edit, pixel for pixel');
  assert.equal(at(shot, 340, 180)[3], 0, 'erased pixels stay transparent');
  assert.deepEqual(await history(), { undo: false, redo: false });
  await open('images', 'halves-low.jpg', jpegLow.bytes);
  await opened('images', 'halves-low.jpg');
  await shown('400 × 200');
}

/** The fixture's own pixels, decoded by the browser. */
async function fixtureShot(page, png) {
  return page.evaluate(async (b64) => {
    const img = new Image();
    img.src = 'data:image/png;base64,' + b64;
    await img.decode();
    const c = document.createElement('canvas');
    c.width = img.width; c.height = img.height;
    const g = c.getContext('2d');
    g.drawImage(img, 0, 0);
    return { w: c.width, h: c.height, data: [...g.getImageData(0, 0, c.width, c.height).data] };
  }, png.toString('base64'));
}

export async function checkImageFilmstrip(page, { app, ready, driver }) {
  const { open, opened, menu } = driver(page);
  const { shown, at, close } = helpers(page);
  await page.goto(app + 'en/images/');
  await ready(page);
  const png = await fixture(page);
  await open('images', 'one.png', png);
  await opened('images', 'one.png');
  // Image ▸ Add images… opens a multi-file picker; the filmstrip opens with three thumbnails.
  const [chooser] = await Promise.all([page.waitForEvent('filechooser'), menu('images', ['Image', 'Add images…'])]);
  assert.equal(chooser.isMultiple(), true);
  const tall = await page.evaluate(() => {
    const c = document.createElement('canvas');
    c.width = 30; c.height = 70;
    const g = c.getContext('2d');
    g.fillStyle = '#10c040'; g.fillRect(0, 0, 30, 70);
    return c.toDataURL('image/png').split(',')[1];
  });
  await chooser.setFiles([{ name: 'two.png', mimeType: 'image/png', buffer: Buffer.from(tall, 'base64') },
    { name: 'three.png', mimeType: 'image/png', buffer: png }]);
  await page.waitForSelector('#images .workspace.with-sidebar .kit-thumb:nth-child(3) canvas');
  await page.waitForSelector('#images .image-position:text-is("3 / 3")');
  assert.equal(await page.getAttribute('#images .strip-panel-toggle.sidebar', 'aria-pressed'), 'true');
  await page.locator('#images .kit-thumb').nth(1).click();
  let shot = await shown('30 × 70');
  assert.ok(close(at(shot, 5, 5), [16, 192, 64, 255]));
  // Each picture keeps its own history: rotate the second, step to the first (unchanged), back to the second.
  await page.click('#images .tool[aria-label="Rotate clockwise"]');
  await shown('70 × 30');
  await page.locator('#images .image-stage').focus();
  await page.keyboard.press('ArrowLeft');
  await page.waitForSelector('#images .image-position:text-is("1 / 3")');
  await shown('200 × 100');
  assert.equal(await page.locator('#images .tool[aria-label="Undo"]').isDisabled(), true);
  await page.keyboard.press('ArrowRight');
  await shown('70 × 30');
  await page.click('#images .tool[aria-label="Undo"]');
  await shown('30 × 70');
  await menu('images', ['Image', 'Close this image']);
  await page.waitForSelector('#images .image-position:text-is("2 / 2")');
}

export async function checkImagePhone(page, { app, ready, driver }) {
  const { open, opened } = driver(page);
  const { shown, toolButton, drag } = helpers(page);
  await page.goto(app + 'en/images/');
  await ready(page);
  await open('images', 'phone.png', await fixture(page));
  await opened('images', 'phone.png');
  await shown('200 × 100');
  // Panels start closed on a phone and open over the canvas.
  assert.equal(await page.locator('#images .workspace.with-inspector').count(), 0);
  await page.click('#images .strip-panel-toggle.inspector');
  await page.waitForSelector('#images .workspace.with-inspector .image-adjust');
  const panel = await page.locator('#images .workspace-inspector').boundingBox();
  assert.ok(panel.width <= 390, 'the inspector fits the phone width');
  await page.click('#images .strip-panel-toggle.inspector');
  const strip = await page.locator('#images .toolbar').boundingBox();
  assert.ok(strip.width <= 390, 'the tool strip stays inside the screen');
  await toolButton('pen').scrollIntoViewIfNeeded();
  await toolButton('pen').click();
  await drag([20, 50], [180, 50]);
  await page.waitForFunction(() => !document.querySelector('#images .tool[aria-label="Undo"]').disabled);
}

// Standalone: node test/images-ui.mjs [--dir dist]
if (import.meta.url === `file://${process.argv[1]}`) {
  const { join, dirname, resolve } = await import('node:path');
  const { fileURLToPath } = await import('node:url');
  const { serveApp } = await import('./serve.mjs');
  const { chromium } = await import('playwright');
  const root = join(dirname(fileURLToPath(import.meta.url)), '..');
  const dir = resolve(process.argv.includes('--dir') ? process.argv[process.argv.indexOf('--dir') + 1] : join(root, 'dist'));
  const server = await serveApp(dir, join(root, 'test/fixtures/hosting-headers'));
  const app = `${server.origin}/app/`;
  const browser = await chromium.launch({ headless: true, executablePath: process.env.CHROMIUM_PATH || undefined });
  const ready = async (page) => page.waitForFunction(() => document.body.dataset.ready === 'true', null, { timeout: 90_000 });
  const { readFileSync } = await import('node:fs');
  const driver = (page) => ({
    open: (section, file, buffer) => page.setInputFiles(`#file-input-${section}`, { name: file, mimeType: 'application/octet-stream', buffer }),
    opened: (section, file) => page.waitForFunction(([section, file]) => {
      const editor = document.querySelector(`#${section} .editor:not([hidden])`);
      return editor && editor.querySelector('.file-name')?.value === file.slice(0, file.lastIndexOf('.')) && !editor.querySelector('.editor-body > .loading')
        && editor.querySelector('.image-dimensions');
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
  let failed = false;
  for (const [name, check, options] of [['editor', checkImageEditor, {}], ['filmstrip', checkImageFilmstrip, {}],
    ['phone', checkImagePhone, { viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true }]]) {
    const context = await browser.newContext({ acceptDownloads: true, viewport: { width: 1440, height: 900 }, ...options });
    const page = await context.newPage();
    const errors = [];
    page.on('pageerror', (e) => errors.push(e.message));
    page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
    try {
      await check(page, { app, ready, driver });
      assert.deepEqual(errors, []);
      console.log(`ok   images ${name}`);
    } catch (error) {
      failed = true;
      console.log(`FAIL images ${name}\n${error.stack}`);
      await page.screenshot({ path: `/tmp/images-${name}.png` }).catch(() => {});
    }
    await context.close();
  }
  await browser.close();
  await server.close();
  process.exit(failed ? 1 : 0);
}
