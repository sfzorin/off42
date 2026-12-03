import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

const action = (name, value) => ({id:name, name:'run_editor_action',args:{action:name,...(value === undefined ? {} : {value})}});

// The provider chooses only IDs from the actual editor's returned actions. All file transforms and exports run normally.
async function chatDownload(page, kind, prompt, choose, downloadBytes, expectedErrors = {}) {
  const errors = [];
  const available = [];
  const challenge = route => route.fulfill({contentType:'text/html',
    body:'<script>parent.postMessage({off42Challenge:"fixture"},location.origin)</script>'});
  const assistant = route => {
    if (route.request().method() === 'GET') return route.fulfill({json:{sitekey:'fixture'}});
    const request = route.request().postDataJSON();
    let reply;
    if (!request.continuation) {
      if (request.kind !== kind) errors.push('wrong editor: ' + request.kind);
      reply = {continuation:'listing',commands:[{id:'list',name:'list_editor_actions',args:{}}]};
    } else if (request.continuation === 'listing') {
      const list = JSON.parse(request.results[0].content);
      available.push(...list.actions);
      if (list.next_offset !== null) {
        reply = {continuation:'listing',commands:[{id:'more',name:'list_editor_actions',args:{offset:list.next_offset}}]};
      } else {
        const commands = choose(available).map((command,i)=>({...command,id:String(i)}));
        for (const command of commands) if (!available.some(a=>a.id === command.args.action)) errors.push(command.args.action);
        reply = {continuation:'finished',commands};
      }
    } else {
      for (const item of request.results) {
        const result = JSON.parse(item.content);
        const expected = expectedErrors[item.id];
        if (expected ? !expected.test(result.error ?? '') : result.status !== 'done')
          errors.push(result.error ?? result.status ?? item.content);
      }
      reply = {text:'Completed.'};
    }
    return route.fulfill({json:reply});
  };
  await page.route('**/api/assistant',assistant);
  await page.route('**/app/challenge/?*',challenge);
  try {
    await page.getByRole('button',{name:'File assistant',exact:true}).click();
    const panel = page.getByRole('dialog',{name:'File assistant'});
    const agree = panel.getByRole('button',{name:'Agree and continue'});
    if (await agree.isVisible()) await agree.click();
    await panel.getByRole('textbox').fill(prompt);
    const download = await downloadBytes(()=>panel.getByRole('button',{name:'Send',exact:true}).click());
    await panel.getByText('Completed.',{exact:true}).waitFor();
    assert.deepEqual(errors,[]);
    await panel.getByRole('button',{name:'Close assistant'}).click();
    return download;
  } finally {
    await page.unroute('**/api/assistant',assistant);
    await page.unroute('**/app/challenge/?*',challenge);
  }
}

export async function checkImageChat(page, {app,ready,driver}) {
  const {open,opened,downloadBytes} = driver(page);
  await page.goto(app+'en/images/');
  await ready(page);
  const pixels = await page.evaluate(() => {
    const canvas = document.createElement('canvas');
    canvas.width = 3; canvas.height = 2;
    const ctx = canvas.getContext('2d');
    const colors = [10,40,70,100,130,160].flatMap(red=>[red,0,0,255]);
    ctx.putImageData(new ImageData(new Uint8ClampedArray(colors),3,2),0,0);
    return canvas.toDataURL().split(',')[1];
  });
  await open('images','pixels.png',Buffer.from(pixels,'base64'));
  await opened('images','pixels.png');
  const saved = await chatDownload(page,'image','Rotate clockwise, flip horizontally and export PNG',
    ()=>[action('rotate'),action('flip'),action('export_png')],downloadBytes);
  assert.deepEqual([...saved.bytes.subarray(0,8)],[137,80,78,71,13,10,26,10]);
  await open('images','transformed.png',saved.bytes);
  await opened('images','transformed.png');
  const result = await page.locator('#images .image-stage img').evaluate(async image=>{
    await image.decode();
    const canvas = document.createElement('canvas');
    canvas.width=image.naturalWidth; canvas.height=image.naturalHeight;
    const ctx=canvas.getContext('2d');
    ctx.drawImage(image,0,0);
    const rgba=ctx.getImageData(0,0,canvas.width,canvas.height).data;
    return {width:canvas.width,height:canvas.height,red:[...rgba.filter((_,i)=>i%4===0)]};
  });
  assert.deepEqual(result,{width:2,height:3,red:[10,100,40,130,70,160]});
}

export async function checkPdfChat(page, {app,ready,driver,fixtures}) {
  const {open,opened,downloadBytes} = driver(page);
  await page.goto(app+'en/pdf/');
  await ready(page);
  const bytes = readFileSync(join(fixtures,'../../../rust/apps/pdf42/fixtures/page-export.pdf'));
  await open('pdf','page-export.pdf',bytes);
  await opened('pdf','page-export.pdf');
  const saved = await chatDownload(page,'pdf','Rotate only page two clockwise and download the PDF',
    list=>[action('go_to_page','4'),action('go_to_page','2'),
      action(list.find(a=>a.label.endsWith('Rotate clockwise'))?.id ?? 'missing rotation'),action('download')],
    downloadBytes,{0:/existing page from 1 to 3/});
  assert.equal(saved.bytes.subarray(0,4).toString(),'%PDF');
  await open('pdf','rotated.pdf',saved.bytes);
  await opened('pdf','rotated.pdf');
  const canvas = page.locator('#pdf .pdf-canvas[aria-busy="false"] canvas:visible');
  for (const n of [1,2,3]) {
    if (n>1) await page.locator('#pdf .pdf-position + button').click();
    await canvas.waitFor();
    assert.equal(await page.locator('#pdf .pdf-position').textContent(),n+' / 3');
    assert.equal(await canvas.evaluate(c=>c.width>c.height),n===2,'only the target page rotates');
  }
}

export async function checkSlideChat(page, {app,ready,driver}) {
  const {open,opened,downloadBytes} = driver(page);
  await page.goto(app+'en/presentations/');
  await ready(page);
  for (const imported of [false,true]) {
    if (imported) {
      await open('presentations','slide-picture.pptx');
      await opened('presentations','slide-picture.pptx');
    } else {
      await page.click('#presentations .blank-tile');
      await page.locator('#presentations .assistant-launcher').waitFor();
    }
    const title = imported ? 'Revised cover' : 'Coastal towns';
    const first = {title, body:'Sea and mountains', notes:'Introduce the coast'};
    const last = {title:'Antalya',body:'Visit the harbour',notes:'Mention the old town'};
    const count = await page.locator('#presentations .thumb, #presentations .draft-thumb').count();
    const saved = await chatDownload(page,'presentation','Edit the first slide and add a final slide with speaker notes; download',
      ()=>[action('edit_slide',JSON.stringify({title:'Invalid',unknown:true})),action('select_slide','1'),
        action('edit_slide',JSON.stringify(first)),action('add_slide',JSON.stringify(last)),action('download')],
      downloadBytes,{0:/Invalid slide field/});
    assert.equal(saved.bytes.subarray(0,2).toString(),'PK');
    const name = imported ? 'revised.pptx' : 'coast.pptx';
    await open('presentations',name,saved.bytes);
    await opened('presentations',name);
    const thumbs = page.locator('#presentations .thumb');
    assert.equal(await thumbs.count(),count+1);
    for (const [i,expected] of [[0,first],[count,last]]) {
      await thumbs.nth(i).click();
      const stage=page.locator('#presentations .slide-stage');
      await stage.getByRole('heading',{name:expected.title,exact:true}).waitFor();
      await stage.getByText(expected.body,{exact:true}).waitFor();
      assert.equal(await page.locator('#presentations .notes-text').textContent(),expected.notes);
    }
    if (imported) {
      await thumbs.first().click();
      await page.locator('#presentations .slide-stage img').waitFor();
    }
  }
}
