// Headless smoke test: loads the generated wasm package in Node and exercises every exported operation on
// fixtures. Run after `npm run build:wasm` (see README.md). Exits non-zero on the first failure.
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import assert from 'node:assert/strict';
import { readTools, sheetAfterCommand, toolCommand, toolResult } from '../src/assistant-context.ts';
import { validate } from '../../assistant/eval/lib/schema.mjs';
import * as off42 from '../src/wasm/off42_wasm.js';
import { provenanceFixtures } from './provenance-fixtures.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const repo = join(here, '..', '..');
off42.initSync({ module: readFileSync(join(here, '..', 'src', 'wasm', 'off42_wasm_bg.wasm')) });

const fixture = (name) => new Uint8Array(readFileSync(join(here, 'fixtures', name)));
const repoFile = (path) => new Uint8Array(readFileSync(join(repo, path)));
const starts = (bytes, prefix) => prefix.split('').every((c, i) => bytes[i] === c.charCodeAt(0));
const text = (bytes) => new TextDecoder().decode(bytes);

let passed = 0;
function check(name, fn) {
  try {
    fn();
    passed += 1;
    console.log(`ok   ${name}`);
  } catch (error) {
    console.error(`FAIL ${name}\n${error?.stack ?? error}`);
    process.exit(1);
  }
}

check('assistant tools expose the edit engine commands in both editors', () => {
  for (const [kind, source] of [['document', 'document'], ['spreadsheet', 'spreadsheet']]) {
    const definitions = JSON.parse(text(repoFile('assistant/tools/' + kind + '.json')));
    const names = definitions.map(def => def.function.name);
    assert.equal(new Set(names).size, names.length, kind + ' has duplicate tool names');
    const rust = text(repoFile('rust/crates/edit42/src/' + source + '.rs'));
    const commands = rust.split('enum Command {')[1].split('\n}')[0];
    const variants = Array.from(commands.matchAll(/^    ([A-Z]\w+)\s*\{/gm), match => match[1]);
    assert.ok(variants.length >= 13);
    for (const variant of variants) {
      const command = variant.replace(/[A-Z]/g, c => '_' + c.toLowerCase()).slice(1);
      assert.ok(names.includes(command), kind + ' assistant is missing ' + command);
    }
  }
});

check('assistant can edit Unicode ranges, split paragraphs, align and style them in one transaction', () => {
  const doc = off42.editNew('document');
  const schema = JSON.parse(text(repoFile('assistant/tools/document.json')));
  const writes = [];
  const draft = off42.editFork(doc);
  function invoke(name, args) {
    const parameters = schema.find(def => def.function.name === name).function.parameters;
    assert.deepEqual(validate(parameters, args), []);
    const command = toolCommand(name, args);
    const result = JSON.parse(off42.editApply(draft, JSON.stringify(command)));
    if (!readTools.has(name)) writes.push(command);
    return result;
  }
  try {
    const [{ id }] = invoke('get_outline', {}).paragraphs;
    const point = offset => ({ id, offset });
    invoke('insert_text', { at: point(0), text: '☀️ яркий день' });
    invoke('delete', { from: point(3), to: point(9) });
    const { caret } = invoke('split_paragraph', { at: point(3) });
    invoke('set_alignment', { ids: [caret.id], alignment: 'center' });
    invoke('apply_text_style', { from: caret, to: { ...caret, offset: 4 }, bold: true, color: '#993344' });
    const read = invoke('read_range', { ids: [id, caret.id] }).paragraphs;
    assert.deepEqual(read.map(p => p.text), ['☀️ ', 'день']);
    assert.equal(read[1].alignment, 'center');
    assert.equal(read[1].spans[0].color.toLowerCase(), '#993344');
    assert.ok(read[1].spans[0].bold);
    off42.editApply(doc, JSON.stringify(writes));
    assert.ok(JSON.parse(off42.editUndo(doc)).changed);
    assert.equal(JSON.parse(off42.editApply(doc, '{"command":"get_outline"}')).paragraphs[0].text, '');
  } finally {
    off42.editClose(draft);
    off42.editClose(doc);
  }
});

check('assistant keeps the original target worksheet as tabs are moved and deleted', () => {
  const reorder = (sheet, index) => ({ command: 'reorder_sheet', sheet, index });
  const del = sheet => ({ command: 'delete_sheet', sheet });
  assert.equal(sheetAfterCommand(1, reorder(0, 2), '{}'), 0);
  assert.equal(sheetAfterCommand(1, reorder(2, 0), '{}'), 2);
  assert.equal(sheetAfterCommand(1, reorder(1, 2), '{}'), 2);
  assert.equal(sheetAfterCommand(1, del(0), '{"sheet_count":2}'), 0);
  assert.equal(sheetAfterCommand(2, del(2), '{"sheet_count":2}'), 1);
});

check('assistant can target another worksheet without changing the editor tab', () => {
  const book = off42.editOpen(fixture('sheets.xlsx'), 'xlsx');
  try {
    const command = (name, args) => toolCommand(name, args, 0);
    const run = (name, args) => JSON.parse(off42.editApply(book, JSON.stringify(command(name, args))));
    const info = run('get_sheet_info', {});
    assert.ok(info.sheets.length > 1);
    assert.equal(info.sheet_index, 0);
    const next = run('get_sheet_info', { sheet: 1 });
    assert.equal(next.name, info.sheets[1]);
    const original = run('read_cells', { sheet: 0, range: 'D8' });
    run('set_cells', { sheet: 1, range: 'D8', values: [[42]] });
    assert.deepEqual(run('read_cells', { sheet: 1, range: 'D8' }).values, [['42']]);
    assert.deepEqual(run('read_cells', { sheet: 0, range: 'D8' }), original);
  } finally {
    off42.editClose(book);
  }
});

check('version', () => assert.match(off42.version(), /^\d+\.\d+\.\d+$/));

// Documents
const markdown = fixture('sample.md');
let docx;
check('Markdown → DOCX', () => {
  docx = off42.documentConvert(markdown, 'md', 'docx', false);
  assert.ok(starts(docx, 'PK'));
});
check('DOCX → HTML preview', () => {
  const html = off42.documentHtml(docx, 'docx');
  assert.ok(html.includes('Quarterly notes') && html.includes('Revenue'), html);
});
check('DOCX → ODT is refused without consent, allowed when dropping package parts', () => {
  assert.throws(() => off42.documentConvert(docx, 'docx', 'odt', false), /package parts/);
  assert.ok(starts(off42.documentConvert(docx, 'docx', 'odt', true), 'PK'));
});
check('Markdown → RTF and statistics', () => {
  assert.ok(text(off42.documentConvert(markdown, 'md', 'rtf', false)).startsWith('{\\rtf'));
  const info = JSON.parse(off42.documentInfo(markdown, 'md'));
  assert.ok(info.words >= 10, JSON.stringify(info));
});
check('signed LibreOffice DOCX is refused rather than silently unsigned', () => {
  assert.throws(() => off42.documentHtml(repoFile('scripts/office-signatures/fixtures/libreoffice-25.2-signed.docx'), 'docx'), /_xmlsignatures/);
});
check('RTF → HTML preview and Markdown', () => {
  const rtf = off42.documentConvert(markdown, 'md', 'rtf', false);
  assert.ok(off42.documentHtml(rtf, 'rtf').includes('Next steps'));
  assert.ok(text(off42.documentConvert(rtf, 'rtf', 'md', false)).includes('Ship the web version'));
});
check('unsupported document target is an error', () => {
  assert.throws(() => off42.documentConvert(markdown, 'md', 'pdf', false), /Unsupported document format/);
});

// Spreadsheets
const csv = fixture('sample.csv');
let xlsx;
check('CSV → table JSON with calculated formula', () => {
  const book = JSON.parse(off42.spreadsheetJson(csv, 'csv', 1000, 100));
  const total = book.sheets[0].cells.find(([r, c]) => r === 4 && c === 2);
  assert.equal(total?.[2], '12');
});
check('CSV → XLSX → table JSON and values CSV', () => {
  xlsx = off42.spreadsheetConvert(csv, 'csv', 'xlsx');
  assert.ok(starts(xlsx, 'PK'));
  const book = JSON.parse(off42.spreadsheetJson(xlsx, 'xlsx', 1000, 100));
  assert.equal(book.sheets[0].cells.find(([r, c]) => r === 4 && c === 2)?.[2], '12');
  const values = text(off42.spreadsheetValuesCsv(xlsx, 'xlsx', 0)).split('\r\n');
  assert.equal(values[4], 'Total,,12');
});
check('CSV → ODS → table JSON', () => {
  const ods = off42.spreadsheetConvert(csv, 'csv', 'ods');
  const book = JSON.parse(off42.spreadsheetJson(ods, 'ods', 1000, 100));
  assert.equal(book.sheets[0].cells.find(([r, c]) => r === 4 && c === 2)?.[2], '12');
});
check('signed LibreOffice XLSX opens read-only and the saved copy retains the original signature', () => {
  const bytes = repoFile('scripts/office-signatures/fixtures/libreoffice-25.2-signed.xlsx');
  const book = JSON.parse(off42.spreadsheetJson(bytes, 'xlsx', 1000, 100));
  assert.ok(book.sheets.length >= 1);
  assert.equal(book.readOnly, true);
  const session = off42.editOpen(bytes, 'xlsx');
  assert.equal(JSON.parse(off42.editSnapshot(session, '{}')).editable, false);
  assert.throws(() => off42.editApply(session, JSON.stringify({ command: 'set_cells', range: 'A1', values: [['changed']] })), /signed workbook/i);
  assert.deepEqual(off42.editSave(session, 'xlsx', false), bytes);
  off42.editClose(session);
});

// Presentations (sample.pptx was written by ppt42-core)
const pptx = fixture('sample.pptx');
check('PPTX → slide outline', () => {
  const outline = JSON.parse(off42.presentationOutline(pptx, 'pptx'));
  assert.equal(outline.slides.length, 2);
  assert.ok(JSON.stringify(outline).includes('Quarterly review'));
  assert.ok(JSON.stringify(outline).includes('Ship the web version'));
});
check('PPTX root-relative slides, JPEG and table survive a title edit', () => {
  const source = repoFile('rust/crates/ppt42-core/fixtures/rooted-slide-relationships.pptx');
  const outline = bytes => JSON.parse(off42.presentationOutline(bytes, 'pptx')).slides;
  const before = outline(source);
  assert.equal(before.length, 3);
  const originalImage = before[0].objects.find(object => object.image).image;
  assert.match(originalImage, /^data:image\/jpeg;base64,/);
  const table = before[1].objects.find(object => object.cells?.length).cells;
  assert.deepEqual(table[1], ['Cotton rag', 'Soft and matte', 'Drawing']);
  const field = JSON.parse(off42.presentationFields(source, 'pptx', 2));
  assert.equal(field.title, 'Next session');
  const saved = off42.presentationWrite(source, 'pptx', 2, JSON.stringify({title: 'Revised session', body: field.body, notes: field.notes}));
  const after = outline(saved);
  assert.equal(after.length, 3);
  assert.equal(JSON.parse(off42.presentationFields(saved, 'pptx', 2)).title, 'Revised session');
  assert.equal(after[0].objects.find(object => object.image).image, originalImage);
  assert.deepEqual(after[1].objects.find(object => object.cells?.length).cells, table);
});
check('PPTX → ODP → outline and back to PPTX', () => {
  const odp = off42.presentationConvert(pptx, 'pptx', 'odp');
  const outline = JSON.parse(off42.presentationOutline(odp, 'odp'));
  assert.equal(outline.slides.length, 2);
  assert.ok(starts(off42.presentationConvert(odp, 'odp', 'pptx'), 'PK'));
  assert.throws(() => off42.presentationOutline(new Uint8Array([1, 2, 3]), 'pptx'));
});

// PDF and labels
check('PDF fixture info', () => {
  const info = JSON.parse(off42.pdfInfo(repoFile('rust/apps/pdf42/fixtures/page-export.pdf')));
  assert.equal(info.encrypted, false);
  assert.ok(info.pages >= 1);
});
check('codes: QR PNG, Code 128 SVG', () => {
  assert.ok(starts(off42.barcodePng('qr', 'https://off42.cc', 30), '\x89PNG'));
  assert.ok(off42.barcodeSvg('code128', 'OFF42-001', 50, true).startsWith('<svg'));
  // label42 now encodes EAN-13 (with its digit check); an unknown format is refused with the list of formats.
  assert.throws(() => off42.barcodePng('nope', '1', 30), /Choose QR/);
  assert.throws(() => off42.barcodePng('ean13', '1', 30), /EAN-13 needs 12 digits/);
});
check('label sheet PDF from a catalogue stock', () => {
  const stocks = JSON.parse(off42.labelStocks());
  assert.ok(stocks.length > 0);
  const pdf = off42.labelSheetPdf(JSON.stringify({
    stock: stocks[0].id, codeFormat: 'datamatrix', labels: [{ text: 'Box 1', code: 'BOX-1', copies: 2 }],
  }));
  assert.ok(starts(pdf, '%PDF'));
  assert.equal(JSON.parse(off42.pdfInfo(pdf)).pages, 1);
});
check('product marks', () => {
  const marks = JSON.parse(off42.productMarks('en'));
  assert.ok(marks.find((m) => m.id === 'ce'));
  // label42 has mark copy in 11 languages, keyed by the site's codes (zh-Hans, zh-Hant).
  const chinese = JSON.parse(off42.productMarks('zh-Hans'));
  assert.notEqual(chinese.find((m) => m.id === 'kc').name, marks.find((m) => m.id === 'kc').name);
  assert.ok(off42.productMarkSvg('ce', 20).startsWith('<svg'));
  assert.ok(starts(off42.productMarkPng('ce', 20), '\x89PNG'));
});

check('LBL42 through labelCall: gallery, sheet preview, used places, import, sheet PDF, printer file', () => {
  const label = (name, request = {}) => JSON.parse(off42.labelCall(name, JSON.stringify(request)));
  const templates = label('templates', { lang: 'en' });
  assert.deepEqual([...new Set(templates.map((t) => t.shelf))], ['home', 'pro']);
  assert.ok(label('stocks', { query: '70x37' }).length >= 5);
  assert.ok(label('stock', { id: 'apli-01212' }).analogs.length > 0);
  assert.equal(label('printers').length, 6);
  const doc = label('template', { id: 'stock-items', lang: 'en' });
  // The core reports text in a font that is not registered yet; the app loads the template's fonts first.
  assert.ok(label('check', { document: doc }).problems.some((p) => /still loading/.test(p.message)));
  for (const font of label('neededFonts', { document: doc })) {
    const [regular, bold] = font.files.map((file) => readFileSync(join(here, '..', 'public', 'fonts', 'lbl42', file)));
    off42.labelRegisterFont(font.id, regular, bold);
  }
  const report = label('check', { document: doc });
  assert.deepEqual([report.labels, report.pages, report.perPage, report.free, report.problems.length], [6, 1, 24, 18, 0]);
  doc.output.used = [0, 1];
  const preview = label('sheetPreview', { document: doc, index: 0 });
  assert.ok(preview.svg.startsWith('<svg'));
  assert.deepEqual(preview.slots.slice(0, 3), [null, null, 0]);
  assert.equal(label('check', { document: doc }).skipped, 2);
  const table = label('import', { name: 'parts.csv', data: Buffer.from('SKU;Name;Qty\n000742;Bolt;1\n').toString('base64') });
  assert.equal(table.rows[0][0], '000742');
  assert.ok(label('labelSvg', { document: doc, index: 0 }).startsWith('<svg'));
  assert.ok(starts(Buffer.from(label('sheetPdf', { document: doc, test: true }), 'base64'), '%PDF'));
  assert.ok(starts(Buffer.from(label('sheetPdf', { document: doc }), 'base64'), '%PDF'));
  const roll = label('template', { id: 'location', lang: 'en' });
  const file = label('printerFile', { document: roll });
  assert.equal(file.extension, 'zpl');
  assert.ok(starts(Buffer.from(file.data, 'base64'), '^XA'));
  assert.throws(() => off42.labelCall('check', JSON.stringify({ document: { label: { width: 1, height: 1 } } })), /between 5 and 500 mm/);
});

// Signatures and stamps
check('signature designs and PNG', () => {
  const options = JSON.parse(off42.signatureOptions());
  assert.ok(options.forms.length > 0 && options.pens.length > 0 && options.inks.length > 0);
  const designs = JSON.parse(off42.signatureDesigns(3, 0, '123456789'));
  assert.equal(designs.length, 3);
  const png = off42.signaturePng('Anna Smith', designs[0], '42', 'blue', 0, 130);
  assert.ok(starts(png, '\x89PNG'));
});
check('stamp templates and PNG (date supplied by the host)', () => {
  const templates = JSON.parse(off42.stampTemplates('en'));
  assert.notEqual(JSON.parse(off42.stampTemplates('ru'))[0].title, templates[0].title);
  assert.ok(templates.length > 10);
  let drawn = 0;
  for (const t of templates) {
    const values = Object.fromEntries(t.fields.filter((f) => f.date).map((f) => [f.key, '26/11/2026']));
    const png = off42.stampPng(t.id, JSON.stringify(values), '', '7', 0.5);
    assert.ok(starts(png, '\x89PNG'), t.id);
    drawn += 1;
  }
  assert.equal(drawn, templates.length);
});

// Edit sessions (the editing command layer, crates/edit42)
check('edit sessions: open a single-column python-docx file, edit it and reopen the DOCX', () => {
  const bytes = readFileSync(join(here, '../../rust/crates/doc42-core/fixtures/python-docx-single-column.docx'));
  const doc = off42.editOpen(bytes, 'docx');
  const first = JSON.parse(off42.editSnapshot(doc, '{}')).blocks[0].id;
  off42.editApply(doc, JSON.stringify({ command: 'insert_text', at: { id: first, offset: 0 }, text: 'Browser edit: ' }));
  const text = off42.documentHtml(off42.editSave(doc, 'docx', false), 'docx').replace(/<[^>]+>/g, '');
  assert.match(text, /Browser edit: External draft/);
  assert.match(text, /Unaffected paragraph/);
  off42.editClose(doc);
});
check('edit sessions: a blank document edited, undone and saved as DOCX inside wasm', () => {
  const doc = off42.editNew('document');
  const first = JSON.parse(off42.editSnapshot(doc, '{}')).blocks[0].id;
  off42.editApply(doc, JSON.stringify([
    { command: 'insert_text', at: { id: first, offset: 0 }, text: 'Plan\nHire people' },
    { command: 'set_paragraph_style', ids: [first], style: 'heading1' },
  ]));
  const html = off42.documentHtml(off42.editSave(doc, 'docx', false), 'docx');
  assert.match(html, /<h1[^>]*>(<[^>]+>)*Plan/);
  assert.equal(JSON.parse(off42.editUndo(doc)).canUndo, false, 'one request is one Undo step');
  assert.throws(() => off42.editApply(doc, '{"command":"nope"}'), /Invalid command/);
  off42.editClose(doc);
  assert.throws(() => off42.editSnapshot(doc, '{}'), /no longer open/);
});
check('edit sessions: a blank workbook with a formula, an inserted row and a currency format as XLSX', () => {
  const book = off42.editNew('spreadsheet');
  off42.editApply(book, JSON.stringify({ command: 'set_cells', range: 'A1', values: [[2], [3], ['=SUM(A1:A2)']] }));
  off42.editApply(book, JSON.stringify({ command: 'insert_rows', row: 2, count: 1 }));
  off42.editApply(book, JSON.stringify({ command: 'set_number_format', range: 'A4', format: '"€"0.00' }));
  const sheet = JSON.parse(off42.spreadsheetJson(off42.editSave(book, 'xlsx', false), 'xlsx', 10, 10)).sheets[0];
  assert.ok(sheet.cells.some(([r, c, t]) => r === 3 && c === 0 && t === '€5.00'), JSON.stringify(sheet.cells));
  off42.editClose(book);
});

check('new two-slide deck saves title, text and notes in PPTX and ODP', () => {
  const draft=[{title:'План',body:'Первый пункт',notes:'Говорить медленно'},{title:'Итоги',body:'',notes:''}];
  for(const ext of ['pptx','odp']) {
    const bytes=off42.presentationCreate(JSON.stringify(draft),ext);
    const opened=JSON.parse(off42.presentationOutline(bytes,ext)).slides;
    assert.equal(opened.length,2);
    for(const [index,slide] of opened.entries()){
      assert(JSON.stringify(slide).includes(draft[index].title));
      assert(JSON.stringify(slide).includes(draft[index].body));
      assert.equal(slide.notes,draft[index].notes);
    }
  }
});
check('IMG42 rotates pixels and Undo restores their original dimensions', () => {
  const id=off42.imageOpen(fixture('landscape.jpg'));
  const info=action=>JSON.parse(off42.imageEdit(id,action));
  assert.equal(info('info').width,1200);
  const original=off42.imageSave(id,'png',false);
  info('rotate_left'); info('rotate');
  assert.deepEqual(off42.imageSave(id,'png',false),original);
  info('flip_vertical');
  assert.notDeepEqual(off42.imageSave(id,'png',false),original);
  info('flip_vertical');
  assert.deepEqual(off42.imageSave(id,'png',false),original);
  assert.deepEqual(off42.imageSaveFormats(),['png','jpeg','bmp','webp','gif']);
  for (const format of off42.imageSaveFormats()) {
    const again=off42.imageOpen(off42.imageSave(id,format,false));
    assert.equal(JSON.parse(off42.imageEdit(again,'info')).width,1200);
    off42.imageClose(again);
  }
  assert.equal(info('rotate').height,1200);
  const png=off42.imageSave(id,'png',false);
  const reopened=off42.imageOpen(png);
  assert.equal(JSON.parse(off42.imageEdit(reopened,'info')).width,630);
  assert.equal(info('undo').width,1200);
  assert.equal(info('redo').width,630);
  off42.imageClose(id);off42.imageClose(reopened);
});
check('Images editor handle: crop, resize, adjust, markup and marks are separate Undo steps; preview leaves the image alone', () => {
  const id=off42.imgOpen(fixture('landscape.jpg'));
  const apply=op=>JSON.parse(off42.imgApply(id,JSON.stringify(op)));
  const frame=bytes=>[new DataView(bytes.buffer,bytes.byteOffset).getUint32(0,true),new DataView(bytes.buffer,bytes.byteOffset).getUint32(4,true)];
  assert.deepEqual(frame(off42.imgPreview(id,'{"brightness":40}',300)),[300,158]);
  assert.equal(JSON.parse(off42.imgInfo(id)).canUndo,false);
  const ops=[{op:'crop',x:100,y:50,width:600,height:400},{op:'resize',width:300,height:200,quality:'lanczos'},
    {op:'adjust',contrast:20,temperature:10},{op:'stroke',points:[[0,0],[50,50]],width:4,color:[255,0,0,255]}];
  for (const op of ops) apply(op);
  JSON.parse(off42.imgPlace(id,new Uint8Array([0,0,255,255]),1,1,10,10,20,20));
  JSON.parse(off42.imgErase(id,new Uint8Array([1]),0,199,1,1));
  const [w,h]=frame(off42.imgPixels(id));
  assert.deepEqual([w,h],[300,200]);
  for (let i=0;i<ops.length+2;i++) apply({op:'undo'});
  const state=JSON.parse(off42.imgInfo(id));
  assert.deepEqual([state.width,state.height,state.canUndo,state.dirty],[1200,630,false,false]);
  assert.ok(off42.imgSave(id,'jpeg',30,false).length<off42.imgSave(id,'jpeg',95,false).length);
  assert.throws(()=>apply({op:'crop',x:1190,y:0,width:20,height:20}));
  off42.imgClose(id);
});
check('assistant returns complete JSON for oversized reads and completed writes', () => {
  const large = JSON.stringify({text:'😀'.repeat(5000)});
  assert.match(JSON.parse(toolResult(large,1)).error,/smaller|fewer/);
  assert.equal(JSON.parse(toolResult(large,1,true)).applied,true);
  const small=JSON.stringify({value:0});
  assert.equal(toolResult(small,24),small);
});

check('assistant preview keeps stable paragraph ids and a single live Undo', () => {
  const id=off42.editNew('document');
  const draft=off42.editFork(id);
  const commands=[{command:'insert_paragraphs',after_id:1,paragraphs:[{text:'Budget',style:'normal'}]},
    {command:'set_paragraph_style',ids:[2],style:'heading1'}];
  for(const command of commands)off42.editApply(draft,JSON.stringify(command));
  const outline=key=>off42.editApply(key,JSON.stringify({command:'get_outline'}));
  assert(!outline(id).includes('Budget'));
  off42.editApply(id,JSON.stringify(commands));assert.equal(outline(id),outline(draft));
  off42.editUndo(id);assert(!outline(id).includes('Budget'));
  off42.editClose(draft);off42.editClose(id);
});

check('imageProvenance reads C2PA (valid and tampered), IPTC, PNG generator text and camera EXIF; nothing else is unknown', () => {
  const f = provenanceFixtures();
  const read = (file) => JSON.parse(off42.imageProvenance(new Uint8Array(file.bytes)));
  const pick = (p) => [p.verdict, p.source, p.signature];
  let p = read(f.aiC2pa);
  assert.deepEqual(pick(p), ['ai_generated', 'c2pa', 'valid']);
  assert.deepEqual([p.organisation, p.signer, p.issuer, p.model, p.title, p.when],
    ['Example Imaging AI', 'Example Imaging AI Signer', 'OFF42 Test Root', 'ExampleDiffusion 3.0', 'Lighthouse at dusk', '2026-11-30T10:00:00Z']);
  for (const file of [f.aiC2paPng, f.aiC2paWebp]) assert.deepEqual(pick(read(file)), ['ai_generated', 'c2pa', 'valid'], file.name);
  p = read(f.tampered);
  assert.deepEqual(pick(p), ['ai_generated', 'c2pa', 'invalid']);
  assert.match(p.signatureDetail, /content hash mismatch/);
  p = read(f.aiEdit);
  assert.deepEqual([...pick(p), p.ingredients, p.actions.map((a) => a.action)], ['ai_edited', 'c2pa', 'valid', 1, ['c2pa.opened', 'c2pa.edited']]);
  assert.deepEqual(pick(read(f.capture)), ['camera_capture', 'c2pa', 'valid']);
  p = read(f.iptc);
  assert.deepEqual([...pick(p), p.organisation, p.generator], ['ai_generated', 'iptc', 'none', 'Made with Example AI', 'Example Image Model']);
  p = read(f.stableDiffusion);
  assert.deepEqual([...pick(p), p.generator, p.seed, p.sampler], ['ai_generated', 'png_text', 'none', 'Stable Diffusion WebUI', '1234567890', 'DPM++ 2M (Karras)']);
  assert.equal(p.prompt, 'a lighthouse at dusk, oil painting, "dramatic" sky');
  p = read(f.camera);
  assert.deepEqual([...pick(p), p.fields.find((x) => x.key === 'exif.model')?.value], ['camera_capture', 'exif', 'none', 'Canon EOS R6']);
  for (const file of [f.plainPng, f.plainJpeg, { name: 'empty', bytes: new Uint8Array(0) }]) {
    p = read(file);
    assert.deepEqual([...pick(p), p.fields.length], ['unknown', 'none', 'none', 0], file.name);
  }
  // Every fixture is also a picture the image editor opens.
  for (const file of Object.values(f)) off42.imgClose(off42.imgOpen(new Uint8Array(file.bytes)));
});

console.log(`\n${passed} checks passed`);
