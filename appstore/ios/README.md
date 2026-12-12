# App Store preparation for iPad and iPhone

The release consists of seven iOS app records, one each for DOC42, XLS42, PPT42, PDF42, IMG42, SCN42 and LBL42. Add the iOS and macOS versions as platforms on each matching record. A valid iOS distribution profile must match the app’s bundle ID. A profile for another product cannot sign an OFF42 editor. See [the edition table and archive instructions](../../ios/README.md).

The separate listing texts and publisher kit are in [mobile store materials](../mobile/README.md). Each gallery belongs to its own installed edition. The capture workflow produces `store-editors-iphone` and `store-editors-ipad`, with two English screens per app. SCN42 uses camera permission for the system document camera and also imports page images from Files. All resulting PDF pages stay on the device until saved or shared. Answer the export questionnaire for each record after reviewing its actual dependencies, including the shared PDF engine and its cryptographic dependencies for document handling.

## Seven store editions

The publishing kit has one folder per edition under `build/store-publication/materials/<APP>/app-store`. Open its `en-US` folder for the primary copy and the `iphone` and `ipad` galleries. The other locale folders contain the same edition’s translated fields.

In Chrome, open **App Store Connect → Apps** and select the matching product. Under **iOS App**, open the version page. Choose the language, enter its description and keywords, then add the images under **App Previews and Screenshots** for the corresponding display. Click **Save**. The version page shows the saved copy and thumbnails. After App Store Connect processes the matching build, select it under **Build**. The bundle ID and build number are recorded with each IPA in the delivery folder.

Open **App Privacy**, **Age Ratings** and the export-compliance questions for the selected product. SCN42 can use the system camera and processes scans locally. The mobile engine includes third-party PDF cryptography. Keep the export-compliance response aligned with the dependencies and the owner's determination for that product.

## Combined development app

The following listing drafts and privacy notes describe the older combined OFF42 integration app (`cc.off42.office`). Its copy and combined-editor screenshots apply only to that app.

| Item | Where |
| --- | --- |
| Name (≤30), subtitle (≤30), promotional text (≤170), description (≤4000), keywords (≤100 UTF-8 bytes), 20 languages | [listings/](listings) `<language>.json`, written by `python3 appstore/ios/make_listings.py` from [texts.json](texts.json) and the Play listing (`android/play/listing.json`); `--check` (run in CI) checks the limits and that the files are current. `appStoreLocale` names the App Store Connect localization; Filipino has none (`null`) |
| App icon 1024 × 1024 (no transparency) | `ios/OFF42/Assets.xcassets/AppIcon.appiconset/icon-1024.png` (the OFF42 group mark, `ios/scripts/make-icon.py`) |
| Screenshots, iPhone 6.9" (1320 × 2868) and iPad 13" (2752 × 2064 landscape) | CI artifacts `ios-screenshots-iphone-6.9` and `ios-screenshots-ipad-13` show the combined preview on the iPhone and iPad simulators. Use the product-specific captures above for the seven store listings. |
| Support URL | https://off42.cc/en/support/ |
| Marketing URL | https://off42.cc/ |
| Privacy Policy URL | https://off42.cc/en/privacy/ |
| Publisher | Dannie LT UAB · [dnn.cc](https://dnn.cc/) |
| App Review contact | Sergey Zorin, using the private work email configured in App Store Connect |
| Public support | [info@dnn.cc](mailto:info@dnn.cc) |
| Version copyright | 2026 UAB DANNIE LT |
| Category | Productivity (primary); Business (secondary, optional) |
| Price | Free, no in-app purchases |

Keywords avoid other companies' product names (App Review rejects them); `make_listings.py` checks for the obvious
ones. The 19 translated texts were written for this release and should be read by native speakers.

## App Privacy ("nutrition label")

Answer **Data Not Collected**. From the code in this repository:

- No account, analytics, advertising, crash reporting or third-party SDK. The only linked code besides Apple's
  frameworks is the off42 engine (Rust, `rust/crates/off42-mobile`), which takes and returns bytes.
- No network: the app makes no connections; the document preview's `WKWebView` loads only the in-memory page and its
  Content-Security-Policy blocks network loads. CI checks that the binary references no socket or URLSession API
  (`ios/scripts/check-app-bundle.sh`). iOS itself offers no way to remove network access from an app, so the store
  text says "makes no network connections".
- Files are read only when the user picks them (document picker) or sends them to OFF42 ("Open in"/Share); they stay
  in memory. Copies iOS places in `Documents/Inbox` for "Open in" are deleted after reading. Files are written only
  where the user saves them or handed to the app the user shares to (through a temporary file).
- No preferences or other data are stored between launches.

Privacy manifest: `ios/OFF42/PrivacyInfo.xcprivacy` — no tracking, no tracking domains, no collected data types.
One required-reason category is declared: **file timestamp APIs, reason C617.1**, because the binary references
`stat`, `fstat` and `fstatat` through the Rust standard library in the engine (fontdb looks for font files when stamp
text is drawn; file sizes are read). No timestamp is read or leaves the device. **Owner:** check that C617.1 is the
answer you want to give; Apple's reasons do not describe a library probing font paths exactly. CI fails if the binary
references a required-reason category (file timestamps, boot time, disk space) that the manifest does not declare, or
names user-defaults, keyboard, boot-time or disk-space Foundation APIs.

## Export compliance

`ITSAppUsesNonExemptEncryption` is `false` in `ios/OFF42/Info.plist`: the app has no encryption of its own and no
network. (Technical summary, not legal advice; the owner confirms it when App Store Connect asks.)

## Age rating

Answer "None" to every content question (no violence, sexual content, profanity, drugs, gambling, horror, medical
information), no unrestricted web access (the preview shows only the opened file and follows no links), no
user-generated content shared with others, no messaging, no contests. Expected rating: 4+.

## App Review notes (suggested)

"No account is needed. OFF42 opens and converts office files on the device and makes no network connections. To try
it, open a DOCX, XLSX, PPTX or PDF from Files using Open file or Share › OFF42. Use Save as in the toolbar.
Open Labels & codes to create a QR code. To create a signature or stamp image, open a PDF and use its document tools."

The [iOS release instructions](../../ios/README.md#signing-and-release) cover the seven store schemes, local distribution archives and the CI profile names. Current verification and the status of App Store Connect, TestFlight and review are recorded in [STATUS.md](../../STATUS.md).
