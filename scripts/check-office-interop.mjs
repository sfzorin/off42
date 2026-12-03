// Exchange real files between two shipped entry points. Run headlessly, without a server or a token.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { fileURLToPath } from 'node:url';
import { join, resolve } from 'node:path';

const [binary, mode, adapter, corpus] = process.argv.slice(2);
if (!binary || !['--wasm', '--mac', '--mobile', '--from-mac'].includes(mode) || (mode !== '--wasm' && !adapter) || (corpus && mode !== '--mac')) {
  throw new Error('Usage: node scripts/check-office-interop.mjs CLI (--wasm | --mac SWIFT_BIN_DIR [NEW_CORPUS_DIR] | --mobile BRIDGE_BINARY | --from-mac CORPUS_DIR)');
}
const root = mkdtempSync(join(tmpdir(), 'off42-interop-'));
const cli = (args, data) => execFileSync(resolve(binary), args, {
  encoding: 'utf8', input: data === undefined ? undefined : JSON.stringify(data),
});
const stem = 'Смета 👩‍💻';
const slideTitle = 'План работ';
const notes = 'Проверить изображения';
const spreadsheet = '=19+23';
let wasm;
const packageCheck = (...args) => execFileSync(process.platform === 'win32' ? 'python' : 'python3', [
  fileURLToPath(new URL('./tests/office-package.py', import.meta.url)), ...args,
]);

function wasmEdit(input, format, family) {
  const bytes = readFileSync(input);
  if (family === 'slides') {
    return wasm.presentationWrite(bytes, format, 0, JSON.stringify({ title: slideTitle, body: stem + '!', notes }));
  }
  const id = wasm.editOpen(bytes, format);
  try {
    const command = family === 'book'
      ? { command: 'set_cells', sheet: 0, range: 'C3', values: [['=20+23']] }
      : { command: 'insert_text', at: {
          id: JSON.parse(wasm.editSnapshot(id, '{}')).blocks[0].id, offset: [...stem].length,
        }, text: '!' };
    wasm.editApply(id, JSON.stringify(command));
    return wasm.editSave(id, format, false);
  } finally {
    wasm.editClose(id);
  }
}

function editWithClient(input, output, format, family) {
  if (mode === '--wasm') {
    writeFileSync(output, wasmEdit(input, format, family));
  } else if (mode === '--from-mac') {
    const cell = family === 'book' ? ['C3'] : [];
    const original = JSON.parse(cli(['field', 'get', input, '0', ...cell]));
    assert.equal(original.text, family === 'book' ? spreadsheet : stem);
    const text = family === 'book' ? '=20+23' : original.text + '!';
    cli(['field', 'set', input, output, '0', ...cell], { text });
  } else if (mode === '--mobile') {
    execFileSync(resolve(adapter), [input, output, family]);
  } else {
    const executable = { doc: 'DOC42', book: 'XLS42', slides: 'PPT42' }[family];
    execFileSync(join(resolve(adapter), executable), [family === 'doc' ? '--export' : '--convert', input, output]);
  }
}

function seedFile(format, family, path, cell) {
  const changes = { text: family === 'book' ? spreadsheet : stem };
  if (family === 'slides') Object.assign(changes, { title: slideTitle, notes });
  cli(['new', path('blank')]);
  const blank = path('blank');
  packageCheck('add-opaque', blank);
  cli(['field', 'set', blank, path('seed'), '0', ...cell], changes);
  let input = path('seed');
  if (family === 'doc') {
    cli(['edit', input, path('styled')], { command: 'apply_text_style', find: 'Смета', bold: true });
    input = path('styled');
  }
  if (family === 'book') {
    const examples = path('formulas');
    cli(['edit', input, examples], { command: 'set_cells', sheet: 0, range: 'A1:A2',
      values: [['=HYPERLINK("https://example.org","OFF42")'], ['=INFO("recalc")']] });
    input = examples;
  }
  return input;
}

function check(format, family) {
  const path = name => join(root, name + '.' + format);
  const cell = family === 'book' ? ['C3'] : [];
  const input = mode === '--from-mac' ? join(adapter, 'mac.' + format) : seedFile(format, family, path, cell);
  const output = path('returned');
  const didEdit = mode !== '--mac';
  editWithClient(input, output, format, family);
  packageCheck('check-opaque', output);
  if (mode === '--mac') {
    assert(readFileSync(input).equals(readFileSync(output)), format + ' changed on an unedited save');
    const changed = path('native-edited');
    const native = (name, ...args) => execFileSync(join(resolve(adapter), name), args, { encoding: 'utf8' });
    if (family === 'slides') {
      native('PPT42', '--set-notes', output, changed, '1', notes + '!');
      assert.equal(JSON.parse(cli(['field', 'get', changed, '0'])).notes, notes + '!');
    } else if (family === 'book') {
      native('XLS42', '--convert', output, changed, 'freeze');
      assert.match(native('XLS42', '--info', changed), /frozen 3x1/);
      const csv = join(root, format + '-calculated.csv');
      native('XLS42', '--convert', changed, csv);
      assert.match(readFileSync(csv, 'utf8'), /OFF42[^\n]*\nAutomatic/);
    } else {
      native('DOC42', '--replace', output, changed, '👩‍💻', '👩‍💻!');
      assert.equal(JSON.parse(cli(['field', 'get', changed, '0'])).text, stem + '!');
    }
    packageCheck('check-opaque', changed);
  }
  if (corpus) copyFileSync(output, join(corpus, 'mac.' + format));
  const actual = JSON.parse(cli(['field', 'get', output, '0', ...cell]));
  assert.equal(actual.count, 1);
  if (family === 'book') {
    assert.equal(actual.text, didEdit ? '=20+23' : spreadsheet);
    const rows = cli(['text', output]).trim().split(/\r?\n/);
    assert.equal(rows[0].trim(), 'OFF42');
    assert.equal(rows[1].trim(), 'Automatic');
    assert.equal(rows[2].trim(), didEdit ? '43' : '42');
  } else {
    assert.equal(actual.text, stem + (didEdit ? '!' : ''));
    if (family === 'doc') {
      const project = join(root, format + '.doc42');
      cli(['convert', output, project]);
      const runs = JSON.parse(readFileSync(project, 'utf8')).state.blocks[0].Paragraph.runs;
      assert.equal(runs.filter(r => r.style.bold).map(r => r.text).join(''), 'Смета');
      assert(runs.every(r => !r.style.italic && !r.style.underline && !r.style.strike));
    } else {
      assert.equal(actual.title, slideTitle);
      assert.equal(actual.notes, notes);
      assert(cli(['text', output]).includes(stem));
    }
  }
  const exchange = mode === '--from-mac' ? 'Mac → native CLI edit' : 'CLI → ' + mode.slice(2) + ' → CLI';
  console.log(format.toUpperCase() + ' ' + exchange + ' OK');
}

try {
  if (corpus) mkdirSync(corpus);
  if (mode === '--wasm') {
    wasm = await import('../web/src/wasm/off42_wasm.js');
    wasm.initSync({ module: readFileSync(new URL('../web/src/wasm/off42_wasm_bg.wasm', import.meta.url)) });
  }
  for (const [family, formats] of Object.entries({ doc: ['docx', 'odt'], book: ['xlsx', 'ods'], slides: ['pptx', 'odp'] })) {
    for (const format of formats) check(format, family);
  }
  const picture = join(root, 'picture.pptx');
  copyFileSync(new URL('../web/test/fixtures/slide-picture.pptx', import.meta.url), picture);
  const seed = join(root, 'picture-cli.pptx');
  const returned = join(root, 'picture-client.pptx');
  if (mode === '--from-mac') {
    copyFileSync(join(adapter, 'mac-picture.pptx'), seed);
  } else {
    packageCheck('add-opaque', picture);
    cli(['field', 'set', picture, seed, '0'], { title: slideTitle, text: stem, notes });
  }
  editWithClient(seed, returned, 'pptx', 'slides');
  if (corpus) copyFileSync(returned, join(corpus, 'mac-picture.pptx'));
  packageCheck('check-picture', picture, returned);
  packageCheck('check-opaque', returned);
  assert.equal(JSON.parse(cli(['field', 'get', returned, '0'])).text, stem + (mode === '--mac' ? '' : '!'));
  console.log('PPTX embedded picture survives a neighbouring text edit');
  if (mode === '--mobile') {
    const bridge = resolve(adapter);
    execFileSync(bridge, [fileURLToPath(new URL('../rust/apps/pdf42/fixtures/page-export.pdf', import.meta.url)), join(root, 'page.pdf'), 'pdf']);
    execFileSync(bridge, [fileURLToPath(new URL('../rust/crates/win42/fixtures/ocr-english.png', import.meta.url)), join(root, 'mirrored.webp'), 'image']);
    console.log('Mobile PDF rotation and extraction, image transforms and WebP round trip OK');
  }
} finally {
  rmSync(root, { recursive: true, force: true });
}
