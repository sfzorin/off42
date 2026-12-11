import assert from 'node:assert/strict';

export async function checkUtilityChats(page, {app, ready, driver}) {
  const {downloadBytes} = driver(page);
  let actions = [], executed = [], offered = [], kind;
  await page.route('**/app/challenge/?*', route => route.fulfill({
    contentType:'text/html', body:'<script>parent.postMessage({off42Challenge:"fixture"},location.origin)</script>',
  }));
  await page.route('**/api/assistant', route => {
    if (route.request().method() === 'GET') return route.fulfill({json:{sitekey:'fixture'}});
    const request = route.request().postDataJSON();
    if (!request.continuation) {
      kind = request.kind;
      return route.fulfill({json:{continuation:'actions',commands:[
        {id:'list',name:'list_editor_actions',args:{filter:actions[0][0]}},
      ]}});
    }
    if (request.continuation === 'actions') {
      offered = JSON.parse(request.results[0].content).actions;
      return route.fulfill({json:{continuation:'results',commands:actions.map(([action,value], i) =>
        ({id:String(i),name:'run_editor_action',args:{action,value}}))}});
    }
    executed = request.results.map(item => JSON.parse(item.content));
    return route.fulfill({json:{text:'Saved '+actions.at(-1)[0]}});
  });

  async function open(section) {
    await page.goto(app+'en/'+section+'/');
    await ready(page);
    // No floating bubble on the start window: the assistant is the side panel of an open label.
    assert.equal(await page.locator('#'+section+' .assistant-launcher:visible').count(), 0);
    await page.click('#'+section+' .home-new');
    const button = page.locator('#'+section+' .editor-bar .assistant-launcher');
    await button.waitFor();
    await button.click();
    const dialog = page.getByRole('dialog',{name:'File assistant'});
    const consent = dialog.getByRole('button',{name:'Agree and continue'});
    if (await consent.isVisible()) await consent.click();
    return dialog;
  }
  async function exportFrom(dialog, question, commands) {
    actions = commands;
    await dialog.getByRole('textbox').fill(question);
    const saved = await downloadBytes(() => dialog.getByRole('button',{name:'Send',exact:true}).click());
    await dialog.getByText('Saved '+commands.at(-1)[0],{exact:true}).waitFor();
    assert.ok(offered.some(action=>action.id===commands[0][0]));
    assert.equal(executed.length, commands.length);
    for (const result of executed) assert.ok(!result.error, result.error);
    return saved;
  }
  const labels = await open('lbl42');
  const sheet = await exportFrom(labels,'Make a sheet of twelve numbered box labels starting with BOX-.',[
    ['open_template','serials'], ['set_label_count','12'], ['set_serial_prefix','BOX-'], ['download_sheet_pdf'],
  ]);
  assert.equal(kind,'labels');
  assert.equal(sheet.name,'Serial numbers.pdf');
  assert.equal(sheet.bytes.subarray(0,4).toString(),'%PDF');
  await page.waitForFunction(() => /^Labels: 12 · /.test(document.querySelector('#lbl42 .lbl-summary')?.textContent ?? ''));
  assert.equal(await page.inputValue('#lbl42 .lbl-prefix'),'BOX-');
  // The edited sheet is not saved as .lbl42: opening another template asks before discarding it.
  const discard = () => page.locator('#confirm-ok').click({timeout:30_000});
  let asked = discard();
  const printerFile = await exportFrom(labels,'Print three warehouse locations on the Zebra.',[
    ['open_template','location'], ['set_list','Location\nB-01-01-1\nB-01-01-2\nB-01-01-3'], ['set_printer','zebra-zd421-203'],
    ['download_printer_file'],
  ]);
  assert.equal(printerFile.name,'Warehouse location.zpl');
  assert.equal((printerFile.bytes.toString().match(/\^XA/g) ?? []).length,3);
  await asked;
  asked = discard();
  const saved = await exportFrom(labels,'Skip the first place and save the label file.',[
    ['open_template','asset'], ['toggle_used_place','1'], ['save_lbl42'],
  ]);
  await asked;
  assert.equal(saved.name,'Asset tags.lbl42');
  assert.deepEqual(JSON.parse(saved.bytes.toString()).output.used,[0]);

  // Signatures and stamps live in the PDF editor: its assistant signs and stamps the open file, which then downloads.
  await page.setViewportSize({width:390,height:844});
  const files = driver(page);
  await page.goto(app+'en/pdf/');
  await ready(page);
  await files.open('pdf','multi-page.pdf');
  await files.opened('pdf','multi-page.pdf');
  await page.locator('#pdf .assistant-launcher').click();
  const pdf = page.getByRole('dialog',{name:'File assistant'});
  const consent = pdf.getByRole('button',{name:'Agree and continue'});
  if (await consent.isVisible()) await consent.click();
  const signed = await exportFrom(pdf,'Sign as Demo Writer, add an approved stamp and download the PDF.',[
    ['insert_signature','Demo Writer'], ['insert_stamp','office.approved'], ['download'],
  ]);
  assert.equal(kind,'pdf');
  assert.equal(signed.name,'multi-page.pdf');
  assert.equal((signed.bytes.toString('latin1').match(/\/Subtype\s*\/Stamp\b/g) ?? []).length,2,'signature and stamp are on the page');
  await page.keyboard.press('Escape');
  await files.open('pdf','signed.pdf',signed.bytes);
  await files.opened('pdf','signed.pdf');
  await page.waitForFunction(() => document.querySelector('#pdf .pdf-page')?.querySelectorAll('.kit-box').length === 2);
}
