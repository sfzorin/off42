import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { fileSave, withoutFilePickers } from './frame.mjs';

export async function checkAssistantObjects(page, {app, ready, fixtures, driver}) {
  const asset = {
    base64: readFileSync(fixtures + '/landscape.jpg').toString('base64'), mime:'image/jpeg',
    credit:'Fixture photographer · CC BY 4.0', source:'https://commons.wikimedia.org/wiki/File:Fixture.jpg',
  };
  const prompt = 'Add a photo and a comparison table to this document';
  const results = [];
  await page.route('**/app/challenge/?*', route => route.fulfill({
    contentType:'text/html', body:'<script>parent.postMessage({off42Challenge:"fixture"},location.origin)</script>',
  }));
  await page.route('**/api/assistant', route => {
    if (route.request().method() === 'GET') return route.fulfill({json:{sitekey:'fixture'}});
    const data = route.request().postDataJSON();
    if (!data.continuation) return route.fulfill({json:{continuation:'inserted',commands:[
      {id:'photo',name:'insert_image',args:{after_id:0,asset_id:'123456',alt:'Coastline'},asset},
      {id:'table',name:'insert_table',args:{after_id:0,rows:[['Place','Season'],['Antalya','May']]}},
    ]}});
    results.push(...data.results.map(result=>JSON.parse(result.content)));
    return route.fulfill({json:{text:'Added the photo and table.'}});
  });
  await page.goto(app + 'en/documents/');
  await ready(page);
  await page.click('#documents .home-new');
  await page.getByRole('button',{name:'File assistant',exact:true}).click();
  const dialog = page.getByRole('dialog',{name:'File assistant'});
  await dialog.getByRole('button',{name:'Agree and continue'}).click();
  await dialog.getByRole('textbox').fill(prompt);
  await dialog.getByRole('button',{name:'Send',exact:true}).click();
  await dialog.getByText('Added the photo and table.',{exact:true}).waitFor();
  assert.equal(results.length,2);
  assert.ok(results[0].id && results[0].caption_id && results[1].id);
  await dialog.getByRole('button',{name:'Close assistant'}).click();
  const body = page.locator('#documents .doc-page');
  async function checkRendered() {
    await body.getByRole('img',{name:'Coastline'}).waitFor();
    await page.waitForFunction(()=>document.querySelector('#documents .doc-image img')?.naturalWidth > 0);
    assert.deepEqual(await body.locator('table td').allTextContents(),['Place','Season','Antalya','May']);
    assert.ok((await body.textContent()).includes(asset.credit));
    assert.ok((await body.textContent()).includes(asset.source));
  }
  await checkRendered();
  const {downloadBytes,open,opened} = driver(page);
  const saved = await downloadBytes(()=>fileSave(page, 'documents'));
  await page.locator('#documents .bar-tools button[aria-label^="Undo"]').click();
  await body.locator('img').waitFor({state:'detached'});
  assert.equal(await body.locator('td').count(),0);
  assert.ok(!(await body.textContent()).includes(asset.credit));
  await page.locator('#documents .bar-tools button[aria-label^="Redo"]').click();
  await checkRendered();
  await open('documents','Objects.docx',saved.bytes);
  await opened('documents','Objects.docx');
  await checkRendered();
}
