// Generates web/src/apps/spreadsheet-functions/*.json from the macOS XLS42 function catalogue
// (Sources/XLS42/FunctionCatalog*.swift) and its translations (Sources/XLS42/Strings.swift for Russian and Turkish,
// Sources/Shared/Resources/Translations for the other languages). en.json lists every function with its category,
// arguments and description; the other files hold the translated categories and descriptions only.
// Run: node web/scripts/spreadsheet-functions.mjs (the Rust test in off42-wasm checks the engine knows each one).
import { readFileSync, writeFileSync, readdirSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const out = join(root, 'web/src/apps/spreadsheet-functions');
const swift = ['FunctionCatalog.swift', 'FunctionCatalogExtra.swift'].map((f) => readFileSync(join(root, 'Sources/XLS42', f), 'utf8')).join('\n');
const categories = { math: 'Math', statistical: 'Statistical', text: 'Text', logical: 'Logical', date: 'Date & Time',
  lookup: 'Lookup & Reference', information: 'Information', financial: 'Financial', engineering: 'Engineering' };
// LAMBDA works only through a defined name, which the web editor cannot create.
const excluded = new Set(['LAMBDA']);
const functions = [];
for (const m of swift.matchAll(/^\s*f\("([^"]+)",\s*\.(\w+),\s*"((?:[^"\\]|\\.)*)",\s*"((?:[^"\\]|\\.)*)"\)/gm)) {
  const [, name, category, args, summary] = m;
  if (!categories[category]) throw new Error(`Unknown category ${category} for ${name}`);
  if (functions.some((f) => f[0] === name) || excluded.has(name)) continue;
  functions.push([name, categories[category], args.replace(/\\"/g, '"'), summary.replace(/\\"/g, '"')]);
}
if (functions.length < 300) throw new Error(`Only ${functions.length} functions parsed`);
writeFileSync(join(out, 'en.json'), JSON.stringify({ functions }) + '\n');

// Russian and Turkish rows in Strings.swift: ["English", "Русский", "Türkçe"].
const rows = new Map();
for (const m of readFileSync(join(root, 'Sources/XLS42/Strings.swift'), 'utf8').matchAll(/\[\s*"((?:[^"\\]|\\.)*)",\s*"((?:[^"\\]|\\.)*)",\s*"((?:[^"\\]|\\.)*)"\s*\]/g)) {
  rows.set(m[1], { ru: m[2], tr: m[3] });
}
const english = new Set([...Object.values(categories), ...functions.map((f) => f[3])]);
const languages = ['ru', 'tr', ...readdirSync(join(root, 'Sources/Shared/Resources/Translations')).map((f) => f.replace(/\.json$/, ''))];
for (const lang of new Set(languages)) {
  const table = ['ru', 'tr'].includes(lang) ? null : JSON.parse(readFileSync(join(root, 'Sources/Shared/Resources/Translations', `${lang}.json`), 'utf8'));
  const translate = (text) => (table ? table[text] : rows.get(text)?.[lang]);
  const strings = {};
  for (const text of english) {
    const value = translate(text);
    if (value && value !== text) strings[text] = value;
  }
  writeFileSync(join(out, `${lang}.json`), JSON.stringify(strings) + '\n');
  console.log(lang, Object.keys(strings).length, 'of', english.size);
}
console.log('functions', functions.length);
