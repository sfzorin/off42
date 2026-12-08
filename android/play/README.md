# Google Play materials

Each of the seven products in the [Android app list](../README.md) has a separate Google Play record, application ID, bundle and gallery. The [store materials](../../appstore/mobile/README.md) contain the product-specific listing copy. Prepared upload files are grouped under `build/store-publication/materials/<APP>/google-play/`. The older 20-language [combined listing](listing.json) describes the OFF42 preview.

| Item | Where |
| --- | --- |
| Privacy policy | https://off42.cc/en/privacy/ (also in the other 19 language paths, for example https://off42.cc/ru/privacy/) |
| Support page | https://off42.cc/en/support/ |
| Developer | Sergey Zorin |
| Contact email | [s.f.zorin@gmail.com](mailto:s.f.zorin@gmail.com) |

## Data safety

The apps process documents, images and generated artwork on the device. The source manifest omits network permission, advertising, tracking, account and analytics services. For these builds the corresponding collection and sharing declarations are **no data collected** and **no data shared**. A user can choose a file provider or another app as a destination.

- The file editors read files selected in the Android picker, opened through **Open with**, or sent through the share sheet. Current documents and their editing history use private working copies excluded from backup. Closing a file removes its working copy.
- SCN42 can launch the system camera to capture a page into a temporary app cache file. It can also import existing images. Saving the scan writes a PDF to the location the user selects.
- The apps stage exports in backup-excluded storage before opening the save dialog. Share attachments and PDF renderings use private cache files. The manifest disables backup and the extraction rules exclude documents from both cloud backup and device transfer.
- Check the merged manifest for each release. AndroidX can add the app's signature-protected internal receiver permission. The release check rejects additional permissions.

## Bundles and signing

The seven release flavors use the same upload-key configuration documented in the [Android build instructions](../README.md). In Play Console, open the matching package and check **App integrity → App signing → Upload key certificate** before uploading an update. Compare its SHA-256 fingerprint with the output from `keytool -printcert -jarfile app-<product>-release.aab`.

To verify a received bundle with the public upload certificate, run the following from the repository root with bundletool and JDK 17 available. The final line confirms all entries matched the supplied certificate.

```sh
bundletool dump manifest --bundle=DOC42-0.1.0.aab > doc42-manifest.xml
python3 android/scripts/check-product.py doc42 doc42-manifest.xml DOC42-0.1.0.aab --certificate upload-certificate.pem
```

Google Play App Signing manages the signing key for the app users install. A signed local AAB is ready for upload when its application ID, version and upload certificate match the corresponding Play record. Content rating, target audience, testing and review status belong to that individual record.
