// Run from web/ with node test/performance.mjs [path-to-dist]. Use the same host and browser for comparisons.
import { resolve } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { chromium } from 'playwright';
import { serveApp } from './serve.mjs';

const dist = resolve(process.argv[2] || 'dist');
const headers = resolve('test/fixtures/hosting-headers');
const link = { bytesPerSecond: 500_000, latencyMs: 80 };
const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH || undefined });
const percentile = (values, fraction) => Number(values.toSorted((a, b) => a - b)[Math.ceil(fraction * values.length) - 1].toFixed(1));

async function startup(context, app) {
  const p = await context.newPage();
  await p.addInitScript(() => {
    const watch = () => {
      const tile = document.querySelector('#documents .home-open');
      if (tile && !window.tPick) {
        const box = tile.getBoundingClientRect();
        if (box.width && tile.contains(document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2))) window.tPick = performance.now();
      }
      if (document.querySelector('#documents :is(.doc-page, .code-lines)')?.textContent.includes('Benchmark content')) window.tContent = performance.now();
      else requestAnimationFrame(watch);
    };
    requestAnimationFrame(watch);
  });
  await p.goto(app, { waitUntil: 'domcontentloaded' });
  await p.waitForFunction(() => window.tPick);
  await p.setInputFiles('#file-input-documents', { name: 'sample.txt', mimeType: 'text/plain', buffer: Buffer.from('Benchmark content') });
  await p.waitForFunction(() => window.tContent);
  const timings = await p.evaluate(() => ({ pickerMs: Math.round(window.tPick), contentMs: Math.round(window.tContent) }));
  await p.close();
  return timings;
}

async function typing(app, count, paired = false) {
  const context = await browser.newContext();
  try {
    const p = await context.newPage();
    if (paired) await p.addInitScript(() => {
      window.Worker = class extends Worker {
        constructor(...args) {
          super(...args);
          this.addEventListener('message', ({ data }) => {
            if (data.id === window.snapshotRequest) window.snapshotResponse = performance.now();
          });
        }
        postMessage(data, ...args) {
          if (data.name === 'editSnapshot') window.snapshotRequest = data.id;
          return super.postMessage(data, ...args);
        }
      };
    });
    await p.goto(app);
    const md = Array.from({ length: count }, (_, i) => `Paragraph ${i} with simple text.`).join('\n\n');
    await p.setInputFiles('#file-input-documents', { name: 'bench.md', mimeType: 'text/markdown', buffer: Buffer.from(md) });
    const last = p.locator('#documents .doc-page :is([data-para], .md-block)').last();
    await last.click();
    await p.keyboard.press('End');
    await p.evaluate(() => {
      const doc = document.querySelector('.doc-page');
      const before = [...doc.children].slice(0, -1);
      let start;
      window.samples = [];
      window.afterSnapshot = [];
      doc.addEventListener('beforeinput', () => { start = performance.now(); }, true);
      new MutationObserver(() => {
        if (start === undefined) return;
        const end = performance.now();
        window.samples.push(end - start);
        if (window.snapshotResponse >= start) window.afterSnapshot.push(end - window.snapshotResponse);
        start = undefined;
        window.sampleReady?.();
      }).observe(doc, { subtree: true, childList: true, characterData: true });
      window.retained = () => before.filter((el, i) => doc.children[i] === el).length;
    });
    for (let i = 0; i < 40; i++) {
      // Vary the phase relative to vsync, then wait for the mutation itself rather than the next animation frame.
      if (paired) await delay(42 + i * 7 % 23);
      await p.keyboard.type('x');
      if (paired) await p.evaluate(i => window.samples.length > i ? undefined : new Promise(resolve => { window.sampleReady = resolve; }), i);
      else await p.waitForFunction(i => window.samples.length > i, i);
    }
    const { times, after, retained } = await p.evaluate(() => ({ times: window.samples, after: window.afterSnapshot, retained: window.retained() }));
    if (paired) return { times, after };
    return { keys: times.length, p50Ms: percentile(times, .5), p95Ms: percentile(times, .95), retained };
  } finally { await context.close(); }
}

async function compare(before, after) {
  const variants = [];
  try {
    for (const [name, dir] of [['before', before], ['after', after]]) {
      const limited = await serveApp(dir, headers, link), local = await serveApp(dir, headers);
      const context = await browser.newContext();
      const warmUrl = limited.origin + '/app/en/documents/';
      variants.push({ name, limited, local, context, warmUrl, warm: [], keys: new Map() });
      await startup(context, warmUrl);
    }
    for (let pair = 0; pair < 4; pair++) {
      for (const v of pair % 2 ? [...variants].reverse() : variants) {
        v.warm.push(await startup(v.context, v.warmUrl));
        for (const n of [20, 1000]) {
          const sample = await typing(v.local.origin + '/app/en/documents/', n, true);
          const pooled = v.keys.get(n) ?? { times: [], after: [] };
          pooled.times.push(...sample.times);
          pooled.after.push(...sample.after);
          v.keys.set(n, pooled);
        }
      }
    }
    for (const v of variants) {
      console.log(JSON.stringify({ version: v.name, warm: v.warm }));
      for (const [paragraphs, s] of v.keys) console.log(JSON.stringify({ version: v.name, paragraphs, keys: s.times.length,
        p50Ms: percentile(s.times, .5), p95Ms: percentile(s.times, .95), afterSnapshotP50Ms: percentile(s.after, .5),
        afterSnapshotP95Ms: percentile(s.after, .95) }));
    }
  } finally {
    for (const v of variants) { await v.context.close(); await v.limited.close(); await v.local.close(); }
  }
}

async function single() {
  const limited = await serveApp(dist, headers, link);
  try {
    for (let run = 1; run <= 3; run++) {
      const context = await browser.newContext();
      try {
        const app = limited.origin + '/app/en/documents/';
        console.log(JSON.stringify({ run, cold: await startup(context, app), warm: await startup(context, app) }));
      } finally { await context.close(); }
    }
  } finally { await limited.close(); }
  const local = await serveApp(dist, headers);
  try {
    for (const paragraphs of [20, 1000]) console.log(JSON.stringify({ paragraphs, ...await typing(local.origin + '/app/en/documents/', paragraphs) }));
  } finally { await local.close(); }
}

try {
  if (process.argv[2] === '--compare') await compare(resolve(process.argv[3]), resolve(process.argv[4] || 'dist'));
  else await single();
} finally { await browser.close(); }
