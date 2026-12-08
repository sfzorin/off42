# off42-mobile

UniFFI bindings over the off42 cores for the native mobile apps: Kotlin for Android (`android/`, phase 5) and Swift for
iPadOS/iOS (phase 6). See [ARCHITECTURE.md](../../../ARCHITECTURE.md), decisions D10 and D11.

## API

Android and iPadOS use `suite42_app::office` through UniFFI. The browser uses the same Rust services through its WebAssembly binding. Mobile calls accept in-memory bytes and return typed records or output bytes. Each host owns file access, presentation and scheduling.

| Area | Functions |
| --- | --- |
| Files | `file_kind`, `normalized_extension`, `save_formats`, `mime_type`, `version` |
| Documents | `document_convert`, `document_html`, `document_info` |
| Fonts for printing | `register_font(bytes)` (up to 64 MB), `register_font_file(path)` (memory-mapped, read only where printed: pass CoreText font URLs on iOS, for example Apple Color Emoji), `register_font_tables(source)` (a `FontTableSource` callback: whole tables, `sbix` bitmaps read one glyph at a time, for `CTFontCopyTable`), `register_font_folder(path)`. Colour emoji (sbix, CBDT, COLR v0/v1) print as pictures, so apps need not rasterise emoji into a font of their own |
| Spreadsheets | `spreadsheet_open` (→ `Workbook`/`Sheet`/`Cell`), `spreadsheet_convert`, `spreadsheet_values_csv`, `spreadsheet_pdf(bytes, from, options)` (the desktop print: print area, page setup, repeated titles, headers/footers, charts; options JSON `{"allSheets":bool,"sheet":index|"name","charts":bool}`, `""` for the active sheet with charts; `sheet` prints one sheet, 0-based or by name, with its charts) |
| Presentations | `presentation_outline` (→ `Slide`/`SlideObject`), `slide_title_object`, `presentation_convert`, `presentation_pdf(bytes, from, options)` (slides at their size, or A4 notes pages or handouts; options JSON `{"layout":"slides"\|"notes"\|"handouts","handouts":1\|2\|3\|4\|6\|9,"hidden":bool}`) |
| PDF | `pdf_info` (→ `PdfInfo`) |
| Codes, labels, marks | `barcode_png`, `barcode_svg`, `label_stocks`, `parse_label_lines`, `label_sheet_pdf`, `product_marks`, `product_mark_svg`, `product_mark_png` |
| Signatures, stamps | `signature_options`, `signature_designs`, `signature_png`, `stamp_templates`, `stamp_png` |

Errors are `Off42Error` (Kotlin `Off42Exception`, Swift `Off42Error`): `UnsupportedFormat`, `PackagePartsWouldBeLost`
(ask the user, then convert again with `drop_package_parts`), `InvalidInput` and `Failed`, each with the core's English
message. Calls are synchronous; clients run them off the UI thread. Seeds are `u64` supplied by the client from a
secure random source.

The native editing UI creates a blank Office file with `office_blank`, reads a paragraph, spreadsheet cell or slide with `office_read`, and writes it with `office_write`. File contents, formula input, speaker notes and source package handling come from the portable editor.

## Building

Workspace builds compile only the Rust library (`cargo test -p off42-mobile` runs anywhere). The platform libraries
are requested per build with `--crate-type`, as for off42-wasm:

- Android: [`android/scripts/build-rust.sh`](../../../android/scripts/build-rust.sh) (cargo-ndk, `cdylib`).
- iPadOS/iOS: [`rust/scripts/build-mobile-apple.sh`](../../scripts/build-mobile-apple.sh) builds `staticlib`s for
  `aarch64-apple-ios` and `aarch64-apple-ios-sim`, generates `Off42Mobile.swift`, `Off42MobileFFI.h` and the module
  map, and with Xcode creates `Off42MobileFFI.xcframework` in `rust/build/apple`. The iOS workflow
  (`.github/workflows/ios.yml`) runs it on `macos-latest`, type-checks the Swift file against the simulator SDK and builds
  and tests the app in [`ios/`](../../../ios).

Bindings are generated in UniFFI library mode from a built library by the crate's own `uniffi-bindgen` binary
(`--features cli`), so the generator always matches the pinned `uniffi` version (0.33.0). Package and module names are
in [uniffi.toml](uniffi.toml): Kotlin `cc.off42.mobile`, Swift `Off42Mobile`.
