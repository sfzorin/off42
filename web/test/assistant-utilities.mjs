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
    const button = page.locator('#'+section+' .assistant-launcher');
    const box = await button.boundingBox();
    assert.ok(box && box.width >= 44 && box.width === box.height && box.x + box.width <= page.viewportSize().width);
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
  const labels = await open('labels');
  const barcode = await exportFrom(labels,'Make an SVG with the printed product code.',[
    ['set_code_format','code128'], ['set_code_value','OFF42-TEST'], ['set_code_width','55'],
    ['set_code_caption','true'], ['download_code_svg'],
  ]);
  assert.equal(kind,'labels');
  assert.equal(barcode.name,'code128.svg');
  assert.match(barcode.bytes.toString(),/<svg/);
  assert.match(barcode.bytes.toString(),/OFF42-TEST/);
  assert.equal(await page.locator('#code-width').inputValue(),'55');
  const sheet = await exportFrom(labels,'Make a printable sheet of three warehouse labels.',[
    ['set_sheet_width','60'], ['set_sheet_height','28'], ['set_sheet_lines','Warehouse | PART-42 | 3'], ['download_label_pdf'],
  ]);
  assert.equal(sheet.name,'labels.pdf');
  assert.equal(sheet.bytes.subarray(0,4).toString(),'%PDF');
  assert.equal(await page.locator('#sheet-stock').inputValue(),'custom');
  assert.equal(await page.locator('#sheet-preview .filled').count(),3);
  const mark = await exportFrom(labels,'Download the CE artwork at 25 mm.',[
    ['select_product_mark','ce'], ['set_mark_width','25'], ['download_mark_svg'],
  ]);
  assert.equal(mark.name,'ce.svg');
  assert.match(mark.bytes.toString(),/<svg/);
  assert.equal(await page.locator('#marks-detail input[type=number]').inputValue(),'25');

  await page.setViewportSize({width:390,height:844});
  const signatures = await open('signatures');
  const signature = await exportFrom(signatures,'Generate and download the second signature for Demo Writer.',[
    ['set_sig_name','Demo Writer'], ['set_sig_form','2'], ['set_sig_pen','1'], ['set_sig_ink','blue'],
    ['generate_signature_variants'], ['download_signature_png','2'],
  ]);
  assert.equal(kind,'signatures');
  assert.match(signature.name,/Demo-Writer-2\.png$/);
  assert.equal(signature.bytes.subarray(1,4).toString(),'PNG');
  assert.ok(signature.bytes.readUInt32BE(16)>0 && signature.bytes.readUInt32BE(20)>0);
  const stamp = await exportFrom(signatures,'Set up an approved stamp and download its PNG.',[
    ['set_stamp_template','office.approved'], ['set_stamp_field_word','CHECKED'], ['set_stamp_ink','blue'],
    ['new_stamp_impression'], ['download_stamp_png'],
  ]);
  assert.equal(stamp.name,'stamp-office.approved.png');
  assert.equal(stamp.bytes.subarray(1,4).toString(),'PNG');
  assert.ok(stamp.bytes.readUInt32BE(16)>0 && stamp.bytes.readUInt32BE(20)>0);
  assert.ok((await page.locator('#stamp-fields input').evaluateAll(nodes=>nodes.map(input=>input.value))).includes('CHECKED'));
}
