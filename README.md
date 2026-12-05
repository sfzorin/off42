# OFF42

OFF42 is an open-source office toolkit for documents, spreadsheets, presentations, PDFs, images and scans. Edit files on your phone, tablet or computer, automate jobs with the `off42` CLI, or embed the Rust libraries in your own app.

[Open the web editor](https://off42.cc/app/en/documents/) · [Website](https://off42.cc/) · [Сайт на русском](https://off42.cc/ru/) · [CLI and Rust libraries](#command-line-and-rust-libraries)

<a id="install"></a>
<a id="downloads"></a>
<a id="current-status"></a>

## Apps and downloads

| Platform | Edition | Get it |
| --- | --- | --- |
| **Android 8+** | Native offline app for phones and tablets. To install, sign in to GitHub, open a successful build and unzip the `off42-android-debug-apk` artifact. | [Android builds](https://github.com/sfzorin/off42/actions/workflows/android.yml) · [Source](android/) |
| **iOS / iPadOS 17+** | Native offline app for iPhone and iPad. Run it in the Xcode simulator or sign a device build. The default CI artifact is an unsigned IPA for inspection. | [Xcode build guide](ios/README.md#build) · [iOS builds](https://github.com/sfzorin/off42/actions/workflows/ios.yml) |
| **Browser** | Six editors for Office files, PDFs (with signing and stamps), images and labels. Editing runs locally once loaded. The optional online assistant asks before sending file context. | [Open editor](https://off42.cc/app/en/documents/) · [Web guide](web/README.md) |
| **macOS 14+** | Seven native apps for Apple silicon, signed with Developer ID and notarized by Apple. Download one app as a ZIP or get all seven in the disk image. | [Individual apps](https://github.com/sfzorin/off42/releases/tag/v1.0.0-macos-notarized) · [Download DMG](https://github.com/sfzorin/off42/releases/download/v1.0.0-macos-notarized/off42-1.0-arm64-notarized.dmg) |
| **Windows 10 / 11** | Seven native x64 apps. Extract the full preview ZIP to run the unsigned executables. | [Download ZIP](https://github.com/sfzorin/off42/releases/download/v1.0.0-windows-preview.8/off42-1.0.0-windows-preview.8-x64.zip) |
| **Linux** | Experimental x86_64 desktop apps and command line. | [Download tar.gz](https://github.com/sfzorin/off42/releases/download/v1.0.0-linux-preview.3/off42-1.0.0-linux-preview.3-x86_64.tar.gz) |

On Android, iPhone and iPad you can edit a paragraph, change a spreadsheet formula, update slide notes, extract a PDF page or rotate a photo. The same app also makes barcodes, label sheets, signatures and stamps. [Compare features across platforms](PARITY.md)

## Command line and Rust libraries

**Automate file work.** Convert office files, extract text, merge or split PDFs, and generate labels or barcodes with `off42`. Download the [notarized CLI for Apple silicon](https://github.com/sfzorin/off42/releases/download/v1.0.0-macos-notarized/off42-cli-1.0-macos-arm64-notarized.tar.gz). The Linux archive includes the CLI. To install the current CLI from this checkout on macOS, Windows or Linux, run `cargo install --locked --path rust/apps/off42-cli` from the repository root. [Command reference](rust/README.md#off42-command-line-and-the-linux-preview)

```sh
off42 convert notes.md notes.docx
off42 pdf extract contract.pdf 1-3 excerpt.pdf
```

**Embed the editor.** The format crates read and write files in memory. The `edit42` crate adds commands and undo for documents and workbooks. To generate a workbook from another Rust app, clone this repository alongside your project and add `edit42 = { path = "../off42/rust/crates/edit42" }` to its `[dependencies]`.

```rust
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut book = edit42::Session::blank("spreadsheet")?;
    book.apply(r#"{"command":"set_cells","range":"A1","values":[[19,23,"=A1+B1"]]}"#)?;
    std::fs::write("totals.xlsx", book.save("xlsx", false)?)?;
    Ok(())
}
```

The browser editor uses WebAssembly bindings. The Android and iOS apps use Kotlin and Swift bindings generated with UniFFI. [Rust crates](rust/crates/) · [Editing API](rust/crates/edit42/src/lib.rs) · [WebAssembly](rust/crates/off42-wasm/) · [Mobile bindings](rust/crates/off42-mobile/README.md)

<a id="build-and-install-on-macos"></a>
<a id="regression-checks"></a>
<a id="windows-rust-workspace"></a>

**Fonts.** Documents that use Calibri, Cambria, Arial, Times New Roman or Courier New keep their line and page breaks
on computers without those fonts: the open-source [font library](rust/crates/fonts42/README.md) draws them with
metric-compatible substitutes (Carlito, Caladea, Liberation) and adds more families to the font menus. The browser
loads each font only when a document uses it. On the desktop the library is an optional font pack (Font Pack… in
DOC42 on macOS, Help ▸ Font Pack… on Linux); it is not yet published at its download address. The Windows apps draw
with a pack installed in `%LOCALAPPDATA%\off42\fonts` (or `OFF42_FONTS_DIR`) but have no menu to install it yet.

The desktop apps are DOC42 for documents, XLS42 for spreadsheets, PPT42 for slides, PDF42 for PDFs, IMG42 for images and SCN42 for scanning and OCR.

[macOS app and format guide](docs/macos.md) · [Mac build instructions](docs/macos.md#build-and-install-on-macos) · [Regression checks](docs/macos.md#regression-checks) · [Windows guide](rust/README.md#implemented-scope-and-limits) · [MIT license](LICENSE)

## Developer and support

OFF42 is Sergey Zorin’s personal project. For questions about the app, email [s.f.zorin@gmail.com](mailto:s.f.zorin@gmail.com). You can also find [Sergey Zorin on LinkedIn](https://www.linkedin.com/in/sfzorin/).
