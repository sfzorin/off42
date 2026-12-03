# fonts42 — the off42 font library

Open-source fonts shared by DOC42, XLS42, PPT42, IMG42 and (later) LBL42 on macOS, Windows, Linux and the web.
Every font is under the SIL Open Font License 1.1 and covers Latin and Cyrillic (Caladea is Latin only; it is kept
as the only metric match for Cambria).

| Category | Families |
| --- | --- |
| sans | Carlito (= Calibri metrics), Liberation Sans (= Arial), Noto Sans, Inter, Roboto, Open Sans, PT Sans, Montserrat |
| serif | Caladea (= Cambria), Liberation Serif (= Times New Roman), Noto Serif, PT Serif, EB Garamond |
| mono | Liberation Mono (= Courier New), IBM Plex Mono, Roboto Mono |
| display | Oswald, Noto Serif Display |
| script | Caveat, Lobster |

`catalogue.json` is the single source: ids, names, categories, source files and the document fonts each family stands
in for. `metric` names have identical advance widths (text keeps its line and page breaks); `similar` names only look
alike (Segoe UI → Noto Sans, Consolas → IBM Plex Mono, Garamond → EB Garamond). Documents keep the font name they were
written with; only drawing uses the substitute, and only when the computer lacks the named font.

## Building

```sh
python3 -E rust/crates/fonts42/scripts/build-fonts.py          # needs fontTools with brotli
```

The script downloads the sources pinned in `catalogue.json` (google/fonts at a fixed commit, the Liberation Fonts 2.1.5
release), checks each against `sources.lock.json` (SHA-256; `--lock` rewrites the lock after a reviewed update) and
writes `dist/` (not committed):

- `manifest.json` — every face with its family name, files, sizes and SHA-256; read by the apps and the web page.
- `previews.json` — each family's name as SVG outlines, so font menus show the fonts without downloading them.
- `pack/<id>-<style>.ttf` — the desktop font pack (about 20 MB).
- `web/<id>-<style>.<range>.woff2` — browser files split into `latin`, `cyrillic` and `greek`.
- `licences/<id>-LICENSE.txt` — each font's licence, installed and served next to it.

Fonts whose licence declares a Reserved Font Name (Carlito, Liberation, PT Sans/Serif, IBM Plex Mono, Lobster) are not
modified: the pack carries the original files and the browser gets the same font data as one WOFF2 per face. The
others are cut from variable fonts to static 400/700 instances, subset to Latin, Greek and Cyrillic without hinting
and given consistent family/style names.

## Using it

- Rust: `fonts42::resolve("Calibri")` → Carlito (`Match::Metric`); `fonts42::pack::{installed, install_from_dir,
  download, remove}` manage the pack in `<off42 data folder>/fonts` with SHA-256 checks; the `faces` feature keeps
  parsed faces for renderers that draw outlines themselves. egui42 registers the installed pack with egui and draws
  document text in it (`theme::document_font`).
- macOS: `Shared/FontLibrary.swift` registers the pack with Core Text for the process, resolves substitutes the same
  way and installs/removes the pack (Font Pack… in DOC42's font menu).
- Web: `web/scripts/fonts.sh` copies `dist/` to `web/public/fonts/suite/`; `web/src/fonts.ts` loads faces on demand
  into `document.fonts` and keeps them in Cache Storage. Nothing is built into the wasm module.
