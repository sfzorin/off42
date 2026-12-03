//! Windows.Devices.Scanners enumerates installed WIA scanners and their acquisition units.
use super::{decode_files, Input, Pages};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use suite42_app::localization::text;
use windows::{
    core::{Error, Interface, HSTRING},
    Devices::{
        Enumeration::DeviceInformation,
        Scanners::{
            IImageScannerFormatConfiguration, ImageScanner, ImageScannerFormat,
            ImageScannerScanSource,
        },
    },
    Storage::StorageFolder,
    Win32::{
        Devices::ImageAcquisition::WIA_ERROR_PAPER_EMPTY,
        Foundation::E_FAIL,
        System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
    },
};
use windows_future::AsyncStatus;

const FLATBED: &str = "Flatbed";
const FEEDER: &str = "Document Feeder";
const DUPLEX: &str = "Both sides (duplex)";
const SOURCE_UNAVAILABLE: &str = "This part of the scanner (glass or feeder) is not available.";

struct Apartment;
impl Apartment {
    fn open() -> windows::core::Result<Self> {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() };
    }
}

fn device_inputs(id: &str, name: &str, flatbed: bool, feeder: bool, duplex: bool) -> Vec<Input> {
    [
        (FLATBED, flatbed),
        (FEEDER, feeder),
        (DUPLEX, feeder && duplex),
    ]
    .into_iter()
    .filter(|(_, supported)| *supported)
    .map(|(source, _)| Input {
        device_id: id.to_owned(),
        device_name: name.to_owned(),
        source: source.to_owned(),
    })
    .collect()
}

pub fn inputs() -> Result<Vec<Input>, String> {
    enumerate().map_err(|error| error.to_string())
}

fn enumerate() -> windows::core::Result<Vec<Input>> {
    let _apartment = Apartment::open()?;
    let selector = ImageScanner::GetDeviceSelector()?;
    let devices = DeviceInformation::FindAllAsyncAqsFilter(&selector)?.join()?;
    let mut inputs = Vec::new();
    for i in 0..devices.Size()? {
        let device = devices.GetAt(i)?;
        let id = device.Id()?;
        let name = device.Name()?;
        // Disconnected or busy devices can remain registered with WIA.
        let Ok(scanner) = ImageScanner::FromIdAsync(&id).and_then(|op| op.join()) else {
            continue;
        };
        let flatbed = scanner
            .IsScanSourceSupported(ImageScannerScanSource::Flatbed)
            .unwrap_or(false);
        let feeder = scanner
            .IsScanSourceSupported(ImageScannerScanSource::Feeder)
            .unwrap_or(false);
        let duplex = feeder
            && scanner
                .FeederConfiguration()
                .and_then(|config| config.CanScanDuplex())
                .unwrap_or(false);
        inputs.extend(device_inputs(
            &id.to_string(),
            &name.to_string(),
            flatbed,
            feeder,
            duplex,
        ));
    }
    Ok(inputs)
}

/// MaxNumberOfPages counts physical sheets, including when scanning both faces.
fn sheet_limit(image_budget: usize, duplex: bool) -> Result<u32, &'static str> {
    let sheets = image_budget / if duplex { 2 } else { 1 };
    if sheets == 0 {
        return Err("Document is at the acquisition limit");
    }
    Ok(u32::try_from(sheets).unwrap_or(u32::MAX))
}

fn source_mode(value: &str) -> windows::core::Result<(ImageScannerScanSource, bool)> {
    match value {
        FLATBED => Ok((ImageScannerScanSource::Flatbed, false)),
        FEEDER => Ok((ImageScannerScanSource::Feeder, false)),
        DUPLEX => Ok((ImageScannerScanSource::Feeder, true)),
        _ => Err(Error::new(E_FAIL, text(SOURCE_UNAVAILABLE))),
    }
}

/// Select a WIC-decodable format; a feeder can return one file per sheet or multi-frame TIFFs.
fn set_raster_format(config: &IImageScannerFormatConfiguration) -> windows::core::Result<()> {
    for format in [
        ImageScannerFormat::Png,
        ImageScannerFormat::Tiff,
        ImageScannerFormat::DeviceIndependentBitmap,
        ImageScannerFormat::Jpeg,
    ] {
        if config.IsFormatSupported(format)? {
            return config.SetFormat(format);
        }
    }
    Err(Error::new(
        E_FAIL,
        "The scanner has no supported image format",
    ))
}

fn scan_paths(
    input: &Input,
    folder: &std::path::Path,
    cancel: &AtomicBool,
    page_budget: usize,
) -> windows::core::Result<Vec<String>> {
    let (source, duplex) = source_mode(&input.source)?;
    let scanner = ImageScanner::FromIdAsync(&HSTRING::from(&input.device_id))?
        .join()
        .map_err(|error| {
            // FromIdAsync can complete with a null device when it was unplugged after discovery.
            if error.code() == Error::empty().code() {
                Error::new(E_FAIL, text("The scanner is not available"))
            } else {
                error
            }
        })?;
    if !scanner.IsScanSourceSupported(source)? {
        return Err(Error::new(E_FAIL, text(SOURCE_UNAVAILABLE)));
    }
    let format: IImageScannerFormatConfiguration = if source == ImageScannerScanSource::Feeder {
        let config = scanner.FeederConfiguration()?;
        if config.CanScanDuplex()? {
            config.SetDuplex(duplex)?;
        } else if duplex {
            return Err(Error::new(E_FAIL, text(SOURCE_UNAVAILABLE)));
        }
        config.SetMaxNumberOfPages(
            sheet_limit(page_budget, duplex).map_err(|msg| Error::new(E_FAIL, msg))?,
        )?;
        config.cast()?
    } else {
        scanner.FlatbedConfiguration()?.cast()?
    };
    set_raster_format(&format)?;
    let folder = StorageFolder::GetFolderFromPathAsync(&HSTRING::from(folder))?.join()?;
    if cancel.load(Ordering::Acquire) {
        return Ok(Vec::new());
    }
    let operation = scanner.ScanFilesToFolderAsync(source, &folder)?;
    while operation.Status()? == AsyncStatus::Started {
        if cancel.load(Ordering::Acquire) {
            operation.Cancel()?;
            // Wait for the driver to release output files before removing the temporary folder.
            let _ = operation.join();
            return Ok(Vec::new());
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    if cancel.load(Ordering::Acquire) || operation.Status()? == AsyncStatus::Canceled {
        return Ok(Vec::new());
    }
    let files = operation.GetResults()?.ScannedFiles()?;
    let count = files.Size()?;
    if count == 0 {
        return Err(if source == ImageScannerScanSource::Feeder {
            Error::from_hresult(WIA_ERROR_PAPER_EMPTY)
        } else {
            Error::new(E_FAIL, "The scanner returned no pages")
        });
    }
    if count as usize > page_budget {
        return Err(Error::new(E_FAIL, "Acquired images exceed page limit"));
    }
    (0..count)
        .map(|i| Ok(files.GetAt(i)?.Path()?.to_string()))
        .collect()
}

pub(super) fn scan(
    input: &Input,
    cancel: &AtomicBool,
    byte_budget: usize,
    page_budget: usize,
) -> Result<Pages, String> {
    let _apartment = Apartment::open().map_err(|error| error.to_string())?;
    let folder = tempfile::tempdir().map_err(|error| error.to_string())?;
    let paths = scan_paths(input, folder.path(), cancel, page_budget).map_err(|error| {
        if error.code() == WIA_ERROR_PAPER_EMPTY {
            text("The document feeder is empty. Put the pages in and press Scan.")
        } else {
            error.to_string()
        }
    })?;
    decode_files(&paths, byte_budget, page_budget, cancel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advertised_sources_match_acquisition_modes() {
        let options = device_inputs("device-id", "Office", true, true, true);
        assert_eq!(options.len(), 3);
        assert!(options
            .iter()
            .all(|input| input.device_id == "device-id" && input.device_name == "Office"));
        let modes: Vec<_> = options
            .iter()
            .map(|input| source_mode(&input.source).unwrap())
            .collect();
        assert_eq!(
            modes,
            [
                (ImageScannerScanSource::Flatbed, false),
                (ImageScannerScanSource::Feeder, false),
                (ImageScannerScanSource::Feeder, true),
            ]
        );
        assert!(source_mode("unavailable source").is_err());
        assert_eq!(device_inputs("id", "Flatbed", true, false, true).len(), 1);
        assert_eq!(
            device_inputs("id", "Feeder", false, true, false)[0].source,
            FEEDER
        );
    }

    #[test]
    fn feeder_files_preserve_frame_order_and_fail_atomically_at_document_limits() {
        use img42_core::ImageDocument;

        let _apartment = Apartment::open().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let pixels = [[240, 0, 0, 255], [0, 110, 0, 255], [0, 0, 200, 255]];
        let pages: Vec<_> = pixels
            .iter()
            .map(|pixel| ImageDocument::from_rgba(1, 1, pixel.to_vec(), Some((150, 150))).unwrap())
            .collect();
        let first = dir.path().join("sheet.tif");
        let second = dir.path().join("last.png");
        std::fs::write(
            &first,
            ImageDocument::save_tiff_pages(&[&pages[0], &pages[1]])
                .unwrap()
                .0,
        )
        .unwrap();
        std::fs::write(&second, pages[2].save_snapshot_format("png").unwrap().0).unwrap();
        let files = [
            first.to_str().unwrap().to_owned(),
            second.to_str().unwrap().to_owned(),
        ];
        let cancel = AtomicBool::new(false);
        let output = decode_files(&files, 12, 3, &cancel).unwrap();
        assert_eq!(
            output
                .iter()
                .map(|page| page.2.as_slice())
                .collect::<Vec<_>>(),
            pixels
        );
        assert!(decode_files(&files, 8, 3, &cancel).is_err());
        assert!(decode_files(&files, 12, 2, &cancel).is_err());
        cancel.store(true, Ordering::Release);
        assert!(decode_files(&files, 12, 3, &cancel).unwrap().is_empty());
    }

    #[test]
    fn feeder_limits_do_not_split_a_duplex_sheet_or_default_to_one_page() {
        assert_eq!(sheet_limit(5, false), Ok(5));
        assert_eq!(sheet_limit(5, true), Ok(2));
        assert!(sheet_limit(1, true).is_err());
    }
}
