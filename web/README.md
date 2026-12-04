# off42 web

OFF42 opens and saves files in the browser with its Rust cores compiled to WebAssembly. In an open document or editable spreadsheet, the round chat button at the bottom right opens the file assistant. It can draft text, edit the file and answer follow-up questions. The conversation stays in memory while that file is open. After consent, the editor sends each request, recent messages from the same chat and limited file context to its same-origin Worker. Turnstile runs in a separate verification frame. Editing files offline works once the editor has loaded.

## What it does

Each tool has a localized entry page at `/app/<language>/<tool>/`. The tool names are `documents`, `spreadsheets`, `presentations`, `pdf`, `images`, `labels` and `signatures`. Each page includes the tool description, canonical URL, language alternates and navigation in its initial HTML. The drawer switches tools while preserving open files in the tab.

- **Top bar** (home and tool screens): ☰ opens a slide-in drawer with the seven tools, a link to the site's download
  page, About/Privacy links and the engine version (scrim, Esc, focus kept inside); the app logo and name; a search
  over the recent files (on a phone it appears once there is a recent file); a language menu with all 20 languages; Help opens About.
- **Home screen** of a file app: for documents, spreadsheets and presentations a *Blank document* / *Blank spreadsheet* tile first
  (also File ▸ New in the editor; a new file is called "Untitled document.docx" / "Untitled spreadsheet.xlsx" until
  renamed), an *Open from device* tile (or drop a file anywhere on the page; a file opened in the wrong app goes to
  its own) and the *Recent* list with name, time opened and size. Only those three are stored, in this browser's
  `localStorage`; the file contents are not. Files opened in this tab stay in memory and reopen at once; an older
  entry asks for the file again with the file picker. Entries can be removed from the list. New files are not in the
  list (they have no bytes until downloaded).
- **Editor**: a title row (app logo back to the home screen, file name — renaming changes the name of downloads —,
  format badge, "On this device", "Edited"/"Saved" once something was edited, a *Download* pill), a menu bar (File,
  Edit, View, Insert, Format and the app's own menus, Help; keyboard navigable) and one rounded toolbar, then the
  content on a grey canvas. Menus and toolbar carry only what works: New, Open, Download, *Download as ▸* every export
  format, Rename, Print, Close, Undo/Redo, clipboard, zoom, full screen, and per app the items below. *Download*
  returns the file exactly as opened until it is edited, then saves the edited content in the file's format; any
  download of the edited content turns "Edited" into "Saved". Closing an editor, opening another file in its place or
  leaving the page with changes that were not downloaded asks first. Messages appear in one snackbar at the bottom
  start, above the sheet tabs in spreadsheets; a new message replaces the previous one.
- **Phone** (≤ 600 px): a compact bar (back, file name, download, ⋮). The ⋮ menu holds the same commands as the menu
  bar; the toolbar moves to the bottom; touch targets are at least 44 px.

| Input | Shown as | Download as |
| --- | --- | --- |
| DOCX, ODT, RTF, Markdown, HTML, text, or a blank document | An editable A4 page drawn by the engine: paragraphs with their bold/italic/underline/strike, size, font and colour runs, headings, lists, alignment and indents, links (shown, not followed); tables and pictures are shown and not editable. Word count in the toolbar, *Document statistics* (words, characters, paragraphs, format, size); zoom; print. Documents with tracked changes open as before, as the core's HTML on a sandboxed page, marked *View only* | DOCX, ODT, RTF, Markdown, HTML, text |
| XLSX, ODS, XLS (read-only), CSV, or a blank workbook | A full-width grid with column letters and row numbers, sticky headers and the selected row/column highlighted; a formula bar with the cell address (or range) and the cell's input (a formula, not its result), editable; click, shift-click, drag and arrow-key selection with the sum and count of numbers in a status chip; sheet tabs at the bottom, a sheet list and a Sheet menu; calculated, formatted values (bold, italic, underline shown); first 1000 rows × 100 columns; print of the current sheet | XLSX, ODS, CSV, displayed values of a sheet as CSV |
| PPTX, ODP | A slide strip with the selected slide ringed, the slide as a 16:9 card (fit or zoomed) with its text, tables and embedded raster pictures, speaker notes below (can be hidden); arrow keys, Home/End and the Slide menu move between slides; edit titles, body text and notes or append a slide; print of all slides | PPTX, ODP |
| PDF | Page images rendered by a bundled PDFium worker with previous/next navigation, clockwise page rotation, Undo/Redo and export of the current page as PDF; a side panel (toggle) with document properties, bookmark tree, attachments and form fields | PDF |

### Editing

Every change is a command of the editing layer (`rust/crates/edit42`, ARCHITECTURE.md D13), sent to an edit session
in the engine. The document editor updates changed blocks from the snapshot and keeps unaffected paragraphs in place. One user action (or one paste, one toolbar
click) is one request and one Undo step; consecutive typing at the caret is one step until the caret moves or another
command runs. Sessions keep 100 steps. The same JSON commands are meant for the AI assistant.

- **Documents**: typing, Enter (a new paragraph; after a heading it is normal text; in an empty list item it ends the
  list), Backspace/Delete (characters, words with Alt/Ctrl, joining paragraphs; at the start of a heading or list item
  it first makes the paragraph normal text), typing over a selection, paste of plain text (lines become paragraphs),
  cut, input methods (the composed text is committed when composition ends). Toolbar: Undo, Redo, Print, zoom,
  paragraph style (normal text, heading 1–3), bold, italic, underline (with a caret they apply to what is typed next),
  align left/centre/right, bulleted and numbered list, word count. Edit menu: Undo, Redo, Cut, Copy, Paste (Paste
  reads the clipboard through the browser, which may ask; Ctrl/⌘+V always works), Select all. Insert: today's date,
  lists. Format: the styles, bold/italic/underline, the four alignments (justify too), lists. Shortcuts: Ctrl/⌘+Z,
  Ctrl+Y or ⇧⌘Z, Ctrl/⌘+B/I/U.
- **Spreadsheets**: typing in a selected cell replaces it, F2 or a double click edits its input, Enter/Tab (with
  Shift: back) commit and move, arrows commit when typing started the edit, Escape cancels; the formula bar edits the
  active cell (Enter commits); Delete/Backspace clear the selection; Ctrl/⌘+C/X/V copy, cut and paste displayed values
  as tab-separated text. Toolbar: Undo, Redo, Print, zoom, currency (the interface language's currency: $, €, ₽, ¥, …),
  percent, fewer/more decimal places, number formats (automatic, number, currency, percent), bold, italic, insert row
  above, delete rows, insert column left, delete columns, sort A→Z and Z→A by the active column (a single cell sorts
  the table around it, keeping a text header row). Edit, Insert (rows above/below, columns left/right), Format and Data
  menus carry the same commands. Shortcuts: Ctrl/⌘+Z, Ctrl+Y or ⇧⌘Z, Ctrl/⌘+B/I. Inserted or deleted rows and columns
  shift formula references (the core's structural edit). Commands act on the sheet shown.

Print uses the browser's print dialog: the printable content (document, current sheet, slides) is placed in
`#print-root` and print CSS hides the rest of the app.

Conversions use the cores' own encoders and their fidelity rules: a conversion that would lose content the target
format cannot carry is refused with the core's message (for example bookmarks to Markdown, or plain text from a
formatted document). Word and OpenDocument files keep opaque package parts (settings, unknown styles) that only a
same-format save can preserve; converting them to another format asks first and then drops only those parts.
doc42-core refuses digitally signed DOCX files rather than silently dropping the signature.

**Labels & codes** — QR, Data Matrix, Code 128 and Aztec with a live preview as you type and a width control, as
PNG (300 dpi) or SVG; A4 label sheets as PDF from the built-in stock catalogue or a custom size, with a schematic
preview of the first sheet drawn from the stock geometry; the product mark catalogue (CE, UKCA, recycling,
handling, …) with search and category filters, as SVG or PNG (600 dpi).

**Signatures & stamps** — six generated handwritten signature variants at a time (form, pen, ink; a new impression
per variant, new variants on request) and a stamp editor with a live preview, all as transparent PNG. Randomness
comes from Web Crypto; the date in date stamps comes from the browser. The first stamp template depends on the
interface language.

**Loading** — the browser loads the interface language and the engine in parallel. The home screen accepts a file as soon
as the interface appears. The progress indicator shows the engine download while a Web Worker compiles it.
If the engine cannot load, choose *Reload* to retry with the file already selected.

### Limitations

- New and imported presentations support slide titles, body text, speaker notes, adding slides and PPTX/ODP downloads. Imported layouts use outline cards with embedded raster pictures. PDFs support page rotation and single-page extraction. Older XLS workbooks open for viewing.
- The image editor opens and exports PNG, JPEG, BMP, still WebP and single-frame GIF. It rotates in either direction and flips on either axis using IMG42, with Undo and Redo. Animated images require the native app.
- Documents: no editing of tables, pictures, headers/footers, fonts, sizes or colours (they are shown and kept); no
  tracked changes — documents that have them are view-only. Headings are saved as outline levels (Word's navigation
  pane and tables of contents see them; a new DOCX has no heading styles, so Word may show them in the body style while
  ODT, RTF, HTML and Markdown show them as headings). Markdown cannot hold alignment and refuses it with the core's
  message. Rich clipboard content is pasted as plain text.
- Spreadsheets: no fonts, colours, borders, merges, row/column sizes or sheet commands yet. XLSX and ODS files written
  by other programs keep their original package in the core, which refuses sorting and filling there (and number
  formats in ODS); files saved by off42 reopen fully editable. Currency formats use a symbol before or after the
  number (`"€"#,##0.00`, `#,##0.00 "₽"`); bracketed locale codes (`[$€-407]`) are shown unformatted.
- No page rendering or PDF output for documents, spreadsheets or presentations: the cores have no PDF writer for
  them (the desktop apps print through the operating system), while the PDF viewer uses a separate bundled PDFium module.
- Presentations use an outline layout with text, tables and previews of embedded raster pictures.
- Stamps use only the bundled Noto Sans font (Latin, Cyrillic, Greek); stamp templates for Chinese, Japanese,
  Korean, Arabic or Hebrew text need fonts that a browser does not expose to WebAssembly.
- Large spreadsheets show their first 1000 rows and 100 columns. Conversion and printing use the complete sheet.
  Print divides populated regions into page-sized bands with their original row and column headings.
  When the grid has focus, Tab and Shift+Tab move to the surrounding controls. While editing a cell, Tab commits the value and moves to the adjacent cell.
- Messages from the engine (conversion refusals, parse errors) are in English. Stamp template names exist in English,
  Russian and Turkish only, stamp categories and field names in English only; product mark names and descriptions
  exist in 11 languages (other languages show English).
- The engine is one wasm file of 13.2 MB (5.4 MB with gzip -9, 5.2 MB with zstd -3, 4.2 MB with brotli -11; measured with the editing layer of stage 2). The
  site-wide `Cache-Control: no-transform` is replaced for hashed files under `/app/assets/*` in `public/_headers` in the site repository, so Cloudflare may
  compress it (its compression list includes `application/wasm`); whether it does can only be checked after
  deployment, by requesting the wasm file with `Accept-Encoding: br, gzip` and looking at `Content-Encoding`.
  Cloudflare's static assets have no documented support for serving precompressed `.br`/`.gz` copies, so none are
  shipped.

## Languages

The interface uses the 20 languages of off42.cc: `src/locales/<code>.json` are flat catalogs with the same keys
as `en.json` (English is the fallback for a missing key; `{name}` placeholders are filled in by `t()` in
`src/i18n.ts`). The localized tool path sets the language. At the generic entry the app uses the browser preference and falls back to English. The language menu opens the same tool in the selected language. Arabic uses right-to-left layout. The entry description is already in the initial HTML while the engine downloads in parallel. The language is passed to the engine where the cores have translations: `productMarks(lang)`
(label42 mark copy) and `stampTemplates(lang)` (marks42 template titles). Signature forms, pens and inks are
translated in the catalogs (keys `sig.form.<n>`, `sig.pen.<n>`, `ink.<name>`).

## Layout

- `rust/crates/off42-wasm` — the bytes-in/bytes-out API (plain Rust, tested natively with `cargo test`) and its
  wasm-bindgen exports (`src/bindings.rs`, compiled only for `wasm32`).
- `web/src` — the page (`index.html`, `src/main.ts`, `src/style.css`, SVG line icons and app logos in
  `src/icons.ts`; system fonts only, no font downloads), the engine
  worker (`src/engine.worker.ts`) and its async wrapper (`src/engine.ts`: every export becomes
  `call(name, ...args)`; after a wasm trap the worker is replaced, and open edit sessions are lost with it: the page
  reports that the file must be opened again); `src/wasm` is generated and not committed.
- `web/test/smoke.mjs` — Node loads the wasm package and exercises every export on fixtures.
- `web/test/offline.mjs` — checks that the production build is self-contained (CSP, no remote URLs).
- `web/test/ui.mjs` — headless Chromium (Playwright) drives the built page served at `/app/` with the hosting headers in
  `test/fixtures/hosting-headers` by default (`test/serve.mjs`, so the site's Content-Security-Policy applies as on off42.cc): the
  loading screen and the worker; the home screen (no fake tiles, the tile opens the file picker); the drawer (focus
  trap, Esc, scrim, switching apps); About and the language menu (20 languages, current one checked, keyboard);
  each editor through its menu bar, toolbar and keyboard — creating and editing a blank document (typing, Enter,
  Backspace, heading 1 from the style menu, bold with Ctrl/⌘+B, a bulleted list from the toolbar, Undo/Redo from the
  toolbar, keyboard and Edit menu, Edited/Saved, the DOCX download reopened and checked for text, heading, bold and
  list, HTML with the package-parts question, the close question for changes that were not downloaded) and a blank
  workbook (values and a SUM formula typed with Enter, the formula bar, a row inserted above the summed range moving
  and widening the formula, Tab, Undo/Redo, F2, Delete, the formula bar editing a cell, bold, currency format, the
  XLSX download reopened and checked for values, formula, format and bold, values CSV); documents (original download, *Download as* DOCX, ODT,
  RTF, Markdown and HTML with their bytes, statistics, rename, print content and print CSS, zoom, menu keyboard
  navigation, DOCX → ODT package-parts confirmation), recent files (search, reopening from memory, re-prompt after
  a reload, removal), spreadsheets (formula bar, header highlight, range sum, XLSX/ODS/CSV, values CSV, a two-sheet
  workbook `test/fixtures/sheets.xlsx` with tabs, sheet list and Sheet menu, print), routing of a file to its app,
  presentations (creation, edits and speaker notes after reopening, embedded pictures, slide navigation, PPTX/ODP,
  print of every slide) and the PDF fixture `test/fixtures/sample.pdf` (rendered pages, navigation, rotation,
  undo, single-page export and the information panel); one
  snackbar replacing the previous message; codes, label sheets, marks, signature variants and the stamp editor;
  languages (language path with the catalog held back to show that no English appears, language menu, browser default,
  RTL drawer, bar and menus, localized names from the cores), the dark theme and the phone layout (bar sizes, ⋮
  menu with the same commands, bottom toolbar, 44 px targets, no horizontal scrolling); the snackbar never overlaps
  the sheet-tab bar or the phone toolbar. It fails on any request
  outside the page's origin or any page error.
  `--dir /path/to/site/dist/app --headers /path/to/site/public/_headers` tests a site build; `--url <app URL>` tests an app served elsewhere, for
  example by `npx wrangler dev` in the site repository; `--screenshots <dir>` saves screenshots of the main screens.
- `web/scripts/package.sh` and `web/scripts/site-build.mjs` build and verify the website distribution.

To measure picker readiness and visible document content in Chromium, run `node test/performance.mjs dist` from
`web/` with a production build. The local server shares 4 Mbit/s between responses and adds 80 ms of latency per
response. For four alternating pairs of warm opens and 160 individual keystrokes per document size and build,
run `node test/performance.mjs --compare /path/to/baseline/dist dist`. Keystroke timing ends at the DOM mutation.

## Build

Tested with Rust 1.98 (stable), Node 22, wasm-bindgen 0.2.130, Vite 8.3.8, TypeScript 5.9.3 and Playwright 1.65.1.

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130 --locked   # must equal the crate's wasm-bindgen version

cd web
npm ci
npm run build:wasm   # cargo rustc -p off42-wasm --profile wasm-release --target wasm32-unknown-unknown
                     #   --crate-type cdylib, then wasm-bindgen --target web --out-dir src/wasm
npm run build        # type-check and bundle into dist/
npm test             # Node smoke test + self-contained build check
npx playwright install --only-shell chromium && npm run test:ui   # headless browser test
```

`npm run dev` serves the page with hot reload (without the Content Security Policy, which the dev server's
inline scripts would break); `npm run preview` serves `dist/`. Any static file server works for `dist/`; it must
serve `.wasm` as `application/wasm`.

The `wasm-release` Cargo profile (in `rust/Cargo.toml`) optimises for size (`opt-level = "z"`, LTO, one codegen
unit, `panic = "abort"`, stripped symbols); native profiles are unchanged. Against the previous `opt-level = "s"`
without stripping, the engine went from 16,008,161 to 12,885,801 bytes (gzip -9: 6,056,802 → 5,275,968; brotli
-11: 4,534,208 → 4,120,992). `wasm-opt -Oz` (binaryen 132) shrinks it further to 12,262,426 bytes but makes the
compressed file slightly larger (gzip -9 5,299,407, brotli -11 4,159,525) and adds over a minute to the build, so
the build does not run it.
The cdylib crate type is requested on the command line only, so native workspace builds of `off42-wasm` stay a
plain library.

## Website distribution

From this office checkout, build the browser editor and its matching assistant interface with

```sh
npm --prefix web ci
npm --prefix web run package
npm --prefix web run check:package
npm --prefix web run test:ui -- --dir release/app
```

The artifact `web/release/` contains the static app, localized tool names, the server prompt, document and spreadsheet tool definitions, and the schema validator. `BUILD.txt` identifies the inputs by SHA-256 and records the size and SHA-256 of every output. The Web workflow exercises the same package and uploads it as `off42-web`.

In the separate `off42-site` checkout, run `npm run editor:import -- /absolute/path/to/web/release`, then `npm run build && npm run check && npm run test:assistant`. Commit the imported version to update the site's pinned editor. These commands run locally. The product and site can ship on independent schedules.

The bundle uses shared assets under `/app/assets/`. The Worker handles video ranges and `/api/assistant`. Localized tool pages are served
as static assets, whose MIME type follows the file extension (`.wasm` → `application/wasm`, checked with
`wrangler dev` 4.166 and the browser test). Responses carry the site-wide headers from `public/_headers` in the site repository;
its Content-Security-Policy allows `'wasm-unsafe-eval'` and `blob:` images for the app, and the page's own
`<meta>` policy (scripts, styles, wasm and fetches from its own origin only) applies on top of it. The engine
worker is a same-origin script, allowed by `script-src 'self'`. Editor pages revalidate on every visit and carry `no-transform` to prevent edge script injection. Content-hashed
files under `/app/assets/` can be compressed and cached for a year.

## Core crates on wasm32-unknown-unknown

All core crates build for `wasm32-unknown-unknown` (CI checks this): `suite42-core`, `suite42-pdf-text`,
`doc42-core`, `xls42-core`, `ppt42-core`, `pdf42-core`, `img42-core`, `scn42-core`, `label42`, `marks42`.
Changes made for it, all limited to `cfg(target_arch = "wasm32")` dependencies:

- `pdf42-core`, `suite42-pdf-text`: `getrandom` with the `wasm_js` backend (Web Crypto).
- `xls42-core`: `chrono` `wasmbind`, `time` `wasm-bindgen` and `rust_xlsxwriter` `wasm`, so clock reads (formula
  `NOW()`/`TODAY()`, workbook timestamps, ZIP entry dates) go to JavaScript instead of panicking.
- `xls42-core`: `Workbook::from_csv_bytes` (CSV from memory; `open_csv` now reads the file and calls it).

Compiling is not the same as working: code paths that read `std::time::SystemTime`, the file system or threads
panic or fail at run time in the browser. The exported API avoids them (for example the host passes seeds and
dates), and the smoke tests run every export inside wasm. Known paths that would still fail if exposed later:
`marks42::seal::today` and `SeededRandom::fresh_seed`, `doc42-core` revision timestamps (`now_iso8601`),
file-path APIs (`open`, `save_as`, attachments) and `tempfile` users in `img42-core`, `scn42-core` and
`suite42-core`.
