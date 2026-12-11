import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import * as engine from '../src/wasm/off42_wasm.js';

export async function checkScanAssistant(page, {app, ready, driver, fixtures}) {
  const endpoints = [];
  let current, initial, result, selectedActions;
  await page.route('**/app/challenge/?*', route => route.fulfill({
    contentType: 'text/html', body: '<script>parent.postMessage({off42Challenge:"fixture"},location.origin)</script>',
  }));
  await page.route('**/api/assistant', async route => {
    const request = route.request();
    endpoints.push(request.postData() ?? request.method());
    if (request.method() === 'GET') return route.fulfill({json: {sitekey:'fixture'}});
    const body = request.postDataJSON();
    if (!body.continuation) {
      initial = body;
      return route.fulfill({json:{continuation:'list',commands:[{id:'list',name:'list_editor_actions',args:{}}]}});
    }
    if (body.continuation === 'list') {
      selectedActions = JSON.parse(body.results[0].content).actions;
      return route.fulfill({json:{continuation:'action',commands:[{id:'run',name:'run_editor_action',args:current.args}]}});
    }
    result = JSON.parse(body.results[0].content);
    return route.fulfill({json:{text:current.answer}});
  });
  await page.goto(app+'ru/scans/');
  await ready(page);
  const scans = page.locator('#scans');
  // The assistant opens from a button beside Save PDF (a side panel, never a floating bubble); 44 px on a phone.
  const launcher = scans.locator('.scan-head-actions .assistant-launcher');
  assert.equal(await scans.locator('.assistant-chat > .assistant-launcher').count(), 0, 'no floating bubble');
  for (const viewport of [{width:1440,height:900},{width:390,height:844}]) {
    await page.setViewportSize(viewport);
    const bounds=await launcher.boundingBox();
    const least = viewport.width < 600 ? 44 : 30;
    assert.ok(bounds && bounds.width>=least && bounds.height>=least &&
      bounds.x>=0 && bounds.y>=0 && bounds.x+bounds.width<=viewport.width && bounds.y+bounds.height<=viewport.height, JSON.stringify(bounds));
  }
  await page.setViewportSize({width:1440,height:900});
  await launcher.click();
  const chat = scans.getByRole('dialog');
  const consent = chat.locator('.assistant-consent');
  assert.match(await consent.innerText(), /имена файлов и содержимое страниц остаются на устройстве/);
  assert.equal(await chat.locator('form').isVisible(),false);
  assert.deepEqual(endpoints,[]);
  await consent.getByRole('button').click();
  assert.equal(await page.evaluate(()=>localStorage.getItem('off42.assistant.consent.v2')),null);

  const run = async (prompt, args) => {
    current={args,answer:'Ответ на '+prompt};
    await chat.getByRole('textbox').fill(prompt);
    await chat.locator('button[type=submit]').click();
    await chat.getByText(current.answer,{exact:true}).waitFor();
    assert.equal(initial.kind,'scan');
    return JSON.parse(initial.context);
  };
  let state = await run('Сколько страниц?',{action:'get_scan_info'});
  assert.deepEqual(state,{pageCount:0,revision:0,busy:false});
  assert.deepEqual(result.result,state);
  assert.deepEqual(selectedActions.map(a=>a.id),['get_scan_info']);

  const image=await readFile(fixtures+'/landscape.jpg');
  const pdf=await readFile(fixtures+'/multi-page.pdf');
  await scans.locator('input[multiple]').setInputFiles([
    {name:'private-photo-184.jpg', mimeType:'image/jpeg', buffer:image},
    {name:'private-document-731.pdf', mimeType:'application/pdf', buffer:pdf},
  ]);
  engine.initSync({module:await readFile(new URL('../src/wasm/off42_wasm_bg.wasm',import.meta.url))});
  const pageCount=JSON.parse(engine.pdfInfo(pdf)).pages+1;
  const rows=scans.locator('li');
  await rows.nth(pageCount-1).waitFor();
  const titles=rows.locator(':scope > span');
  const original=await titles.allTextContents();
  state=await run('Сколько страниц теперь?',{action:'get_scan_info'});
  assert.deepEqual(state,{pageCount,revision:2,busy:false});
  assert.deepEqual(result.result,state);
  assert.deepEqual(selectedActions.map(a=>a.id),['get_scan_info','move_page']);
  const move=(from,to,revision)=>({action:'move_page',value:[from,to,revision].join(',')});
  await run('Перемести первую страницу в конец.',move(1,pageCount,state.revision));
  assert.equal(result.status,'done');
  assert.deepEqual(result.state,{pageCount,revision:state.revision+1,busy:false});
  const order=()=>titles.allTextContents().then(labels=>labels.map(label=>label.replace(/^\d+\. /,'')));
  const expected=[...original.slice(1),original[0]].map(label=>label.replace(/^\d+\. /,''));
  assert.deepEqual(await order(),expected);

  await run('Проверь старую версию.',move(pageCount,1,state.revision));
  assert.equal(typeof result.error,'string');
  await run('Проверь номер за пределами списка.',move(0,1,state.revision+1));
  assert.equal(typeof result.error,'string');
  assert.deepEqual(await order(),expected);
  assert.doesNotMatch(endpoints.join(' '),/private-photo|private-document|base64|%PDF|data:image|blob:/);
  await chat.locator('.assistant-actions .text-button').click();
  assert.equal(await chat.locator('form').isVisible(),false);
  await page.keyboard.press('Escape');
  const {bytes}=await driver(page).downloadBytes(()=>scans.getByRole('button',{name:'Сохранить PDF'}).click());
  const {handle}=JSON.parse(engine.pdfOpen(bytes,''));
  const originalPdf=JSON.parse(engine.pdfOpen(pdf,'')).handle;
  try {
    const pages=JSON.parse(engine.pdfState(handle)).pages;
    const sourcePages=JSON.parse(engine.pdfState(originalPdf)).pages;
    assert.deepEqual(pages.map(p=>p.box),[...sourcePages.map(p=>p.box),[0,0,900,472.5]]);
  } finally {
    engine.pdfClose(handle);
    engine.pdfClose(originalPdf);
  }
}
