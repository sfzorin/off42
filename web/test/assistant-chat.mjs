import assert from 'node:assert/strict';

export async function checkChatButton(page, section) {
  const editor = page.locator('#' + section + ' .editor');
  const button = editor.locator('.assistant-launcher');
  await button.waitFor();
  const area = await editor.locator('.editor-body').boundingBox();
  const box = await button.boundingBox();
  assert.ok(box.width >= 44 && box.width === box.height, 'round, tappable assistant button');
  assert.ok(await button.evaluate(node => {
    const radius = getComputedStyle(node).borderTopLeftRadius;
    return radius.endsWith('%') ? parseFloat(radius) >= 50 : parseFloat(radius) >= node.offsetWidth / 2;
  }));
  const right = area.x + area.width - box.x - box.width;
  const bottom = area.y + area.height - box.y - box.height;
  assert.ok(right >= 0 && right <= 32 && bottom >= 0 && bottom <= 80,
    'chat button sits in the lower right of the editing area');
  return button;
}

export async function checkDocumentChat(page, { app, ready, shoot }) {
  const prompt = 'напиши мне стишок смешной короткий в этом документе';
  const followUp = 'сделай короче';
  const lines = ['Кот надел очки и шляпу,', 'Взял компьютер к себе в лапы.'];
  const shorter = ['Кот в очках', 'Пишет «мяу».'];
  const firstAnswer = 'Добавил две строки в документ.';
  const nextAnswer = 'Сократил обе строки.';
  const delayedQuestion = 'Покажи ещё один длинный ответ';
  const delayedReply = Promise.withResolvers();
  const requests = [];
  let configurationRequests = 0;
  await page.route('**/app/challenge/?*', route => route.fulfill({
    contentType: 'text/html', body: '<script>parent.postMessage({off42Challenge:"fixture"},location.origin)</script>',
  }));
  await page.route('**/api/assistant', route => {
    if (route.request().method() === 'GET') {
      configurationRequests++;
      return route.fulfill({json: {sitekey: 'fixture'}});
    }
    const data = route.request().postDataJSON();
    if (data.continuation)
      return route.fulfill({json: {text: data.continuation === 'poem' ? firstAnswer : nextAnswer}});
    requests.push(data);
    if (data.prompt === delayedQuestion)
      return delayedReply.promise.then(text => route.fulfill({json: {text}}));
    if (data.prompt === prompt)
      return route.fulfill({json: {continuation: 'poem', commands: [{
        id: 'insert', name: 'insert_paragraphs',
        args: {after_id: 0, paragraphs: lines.map(text => ({text, style: 'normal'}))},
      }]}});
    if (data.prompt === followUp)
      return route.fulfill({json: {continuation: 'shorten', commands: lines.map((find, i) => ({
        id: 'line-' + i, name: 'replace_text', args: {find, replace: shorter[i]},
      }))}});
    return route.fulfill({json: {text: 'Ответ ' + data.prompt}});
  });

  await page.goto(app + 'ru/documents/');
  await ready(page);
  await page.click('#documents .blank-tile');
  const button = await checkChatButton(page, 'documents');
  const dialog = page.getByRole('dialog', {name: 'Помощник по файлу'});
  const log = dialog.getByRole('log', {includeHidden: true});
  const ask = async (question, answer) => {
    await dialog.getByRole('textbox').fill(question);
    await dialog.getByRole('button', {name: 'Отправить', exact: true}).click();
    await log.getByText(answer, {exact: true}).waitFor();
  };
  const documentText = () => page.locator('#documents .doc-page [data-para]').allTextContents();
  const initial = await documentText();
  await button.click();
  assert.equal(await button.getAttribute('aria-expanded'), 'true');
  assert.equal(configurationRequests, 0);
  assert.equal(requests.length, 0);
  await dialog.getByRole('button', {name: 'Согласиться и продолжить'}).click();
  await ask(prompt, firstAnswer);
  const poem = await documentText();
  assert.deepEqual(poem.filter(Boolean), lines);
  assert.deepEqual(requests[0].history ?? [], []);
  await dialog.getByRole('button', {name: 'Закрыть помощника'}).click();
  assert.equal(await button.getAttribute('aria-expanded'), 'false');
  await button.click();
  await log.getByText(prompt, {exact: true}).waitFor();
  await log.getByText(firstAnswer, {exact: true}).waitFor();
  await ask(followUp, nextAnswer);
  assert.deepEqual(requests[1].history, [{user: prompt, assistant: firstAnswer}]);
  assert.deepEqual(await log.locator('.assistant-message p').allTextContents(), [prompt, firstAnswer, followUp, nextAnswer]);
  assert.deepEqual((await documentText()).filter(Boolean), shorter);
  await shoot(page, 'assistant-document-conversation');

  // The floating conversation leaves the editor controls available. One Undo reverts both replacements.
  const undo = page.locator('#documents .toolbar button[aria-label^="Отменить"]');
  await undo.click();
  await page.locator('#documents .doc-page').getByText(lines[0], {exact: true}).waitFor();
  assert.deepEqual(await documentText(), poem);
  await undo.click();
  await page.waitForFunction(() => !document.querySelector('#documents .doc-page').textContent.trim());
  assert.deepEqual(await documentText(), initial);

  // After enough short turns only the four most recent pairs travel with the next message.
  for (let i = 1; i <= 5; i++) await ask('Вопрос ' + i, 'Ответ Вопрос ' + i);
  assert.deepEqual(requests.at(-1).history, [1, 2, 3, 4].map(i => ({user: 'Вопрос ' + i, assistant: 'Ответ Вопрос ' + i})));
  assert.equal(await log.getByText(prompt, {exact: true}).count(), 1, 'earlier turns remain in the visible transcript');
  const longQuestion = 'Длинный вопрос ' + 'а'.repeat(1900);
  for (const suffix of ['1', '2']) await ask(longQuestion + suffix, 'Ответ ' + longQuestion + suffix);
  assert.ok(await log.evaluate(node => node.scrollHeight - node.clientHeight - node.scrollTop <= 2),
    'the last line of a long reply stays in view when following the conversation');
  await ask('Последняя реплика', 'Ответ Последняя реплика');
  assert.deepEqual(requests.at(-1).history, [{user: longQuestion + '2', assistant: 'Ответ ' + longQuestion + '2'}],
    'the character budget drops older long turns before sending a new request');
  await dialog.getByRole('textbox').fill(delayedQuestion);
  await dialog.getByRole('button', {name: 'Отправить', exact: true}).click();
  await log.getByText('Обрабатываю запрос…', {exact: true}).waitFor();
  await log.hover();
  await page.mouse.wheel(0, -100000);
  await page.waitForFunction(() => document.querySelector('.assistant-transcript').scrollTop === 0);
  const longReply = 'Ещё один ответ\n'.repeat(80).trim();
  delayedReply.resolve(longReply);
  await log.getByText(longReply, {exact: true}).waitFor();
  assert.equal(await log.evaluate(node => node.scrollTop), 0, 'a new reply preserves the position of a reader at the top');
  await page.locator('#documents .logo-button').click();
  await page.click('#documents .blank-tile');
  await button.click();
  assert.equal(await log.locator('.assistant-message').count(), 0);
  await ask('Новый документ', 'Ответ Новый документ');
  assert.deepEqual(requests.at(-1).history ?? [], []);
  assert.notEqual(requests.at(-1).session, requests[0].session);
  await dialog.getByRole('button', {name: 'Отозвать согласие'}).click();
  assert.equal(await log.locator('.assistant-message').count(), 0);
  await dialog.getByRole('button', {name: 'Согласиться и продолжить'}).click();
  await ask('После согласия', 'Ответ После согласия');
  assert.deepEqual(requests.at(-1).history ?? [], []);
}
