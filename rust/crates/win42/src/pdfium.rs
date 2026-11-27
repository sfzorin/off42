pub use suite42_pdf_raster::pdfium::*;
#[cfg(test)]
use std::sync::{atomic::AtomicBool, Arc};
#[cfg(test)]
use windows_sys::Win32::Graphics::Gdi::HDC;

#[cfg(test)]
mod tests {
    use super::*;
    pub(super) fn fixture() -> Arc<[u8]> {
        let body =
            b"q 1 0 0 rg 20 30 40 40 re f Q\nq 0 0 1 rg 110 110 m 175 125 l 135 180 l h f Q\n";
        let objects = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Contents 4 0 R >>".to_vec(),
            [
                format!("<< /Length {} >>\nstream\n", body.len()).into_bytes(),
                body.to_vec(),
                b"endstream".to_vec(),
            ]
            .concat(),
        ];
        let mut data = b"%PDF-1.4\n".to_vec();
        let mut offsets = vec![0];
        for (i, object) in objects.iter().enumerate() {
            offsets.push(data.len());
            data.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
            data.extend_from_slice(object);
            data.extend_from_slice(b"\nendobj\n");
        }
        let xref = data.len();
        data.extend_from_slice(
            format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len()).as_bytes(),
        );
        for offset in offsets.iter().skip(1) {
            data.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }
        data.extend_from_slice(
            format!(
                "trailer\n<< /Root 1 0 R /Size {} >>\nstartxref\n{xref}\n%%EOF\n",
                offsets.len()
            )
            .as_bytes(),
        );
        data.into()
    }
    #[test]
    fn bounded_preview_renders_expected_pixels_and_releases_the_shared_engine() {
        let bytes = fixture();
        let cancel = AtomicBool::new(false);
        let doc = Document::open(bytes.clone(), &cancel).unwrap();
        assert_eq!(doc.page_count(), 1);
        assert_eq!(doc.dimensions(0).unwrap(), (200., 200.));
        let (w, h, pixels) = doc.render(0, 400, 500).unwrap();
        assert_eq!((w, h), (400, 400));
        assert_eq!(
            &pixels[((300 * w + 100) * 4) as usize..((300 * w + 100) * 4 + 4) as usize],
            &[255, 0, 0, 255]
        );
        assert!(doc.render(0, 5000, 5000).is_err());
        assert!(doc.render(1, 400, 400).is_err());
        assert!(Document::open(bytes.clone(), &AtomicBool::new(true))
            .err()
            .unwrap()
            .contains("cancelled"));
        drop(doc);
        assert!(Document::open(bytes, &cancel).is_ok());
    }
}

#[cfg(test)]
mod print_tests {
    use super::*;
    use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*};
    #[derive(Default, Debug)]
    struct Records {
        paths: usize,
        bitmaps: usize,
        types: std::collections::BTreeMap<u32, usize>,
    }
    unsafe extern "system" fn inspect(
        _: HDC,
        _: *const HANDLETABLE,
        record: *const ENHMETARECORD,
        _: i32,
        data: LPARAM,
    ) -> i32 {
        let counts = &mut *(data as *mut Records);
        *counts.types.entry((*record).iType).or_default() += 1;
        match (*record).iType {
            EMR_FILLPATH | EMR_STROKEANDFILLPATH | EMR_RECTANGLE | EMR_POLYGON | EMR_POLYGON16 => {
                counts.paths += 1
            }
            EMR_STRETCHDIBITS | EMR_SETDIBITSTODEVICE | EMR_ALPHABLEND => counts.bitmaps += 1,
            _ => {}
        }
        1
    }
    #[test]
    fn opaque_pdf_paths_print_as_vectors_in_a_native_metafile() {
        let bytes = super::tests::fixture();
        let doc = Document::open(bytes, &AtomicBool::new(false)).unwrap();
        unsafe {
            let frame = RECT {
                left: 0,
                top: 0,
                right: 7056,
                bottom: 7056,
            };
            let description = crate::wide("OFF42\0PDF vector print probe\0");
            let dc = CreateEnhMetaFileW(
                std::ptr::null_mut(),
                std::ptr::null(),
                &frame,
                description.as_ptr(),
            );
            assert!(!dc.is_null());
            struct MetaDC(HDC);
            impl Drop for MetaDC {
                fn drop(&mut self) {
                    if !self.0.is_null() {
                        unsafe {
                            let file = CloseEnhMetaFile(self.0);
                            if !file.is_null() {
                                DeleteEnhMetaFile(file);
                            }
                        }
                    }
                }
            }
            let mut owned = MetaDC(dc);
            let dpi_x = GetDeviceCaps(dc, LOGPIXELSX as i32);
            let dpi_y = GetDeviceCaps(dc, LOGPIXELSY as i32);
            assert!(dpi_x > 0 && dpi_y > 0);
            doc.print_page(
                0,
                dc,
                [
                    0,
                    0,
                    (200. * f64::from(dpi_x) / 72.).round() as i32,
                    (200. * f64::from(dpi_y) / 72.).round() as i32,
                ],
            )
            .unwrap();
            let file = CloseEnhMetaFile(dc);
            owned.0 = std::ptr::null_mut();
            assert!(!file.is_null());
            struct File(HENHMETAFILE);
            impl Drop for File {
                fn drop(&mut self) {
                    unsafe {
                        DeleteEnhMetaFile(self.0);
                    }
                }
            }
            let file = File(file);
            let mut header: ENHMETAHEADER = std::mem::zeroed();
            assert_eq!(
                GetEnhMetaFileHeader(
                    file.0,
                    std::mem::size_of::<ENHMETAHEADER>() as u32,
                    &mut header
                ),
                std::mem::size_of::<ENHMETAHEADER>() as u32
            );
            assert_eq!(
                (header.rclFrame.right, header.rclFrame.bottom),
                (7056, 7056)
            );
            let mut records = Records::default();
            assert_ne!(
                EnumEnhMetaFile(
                    std::ptr::null_mut(),
                    file.0,
                    Some(inspect),
                    (&mut records as *mut Records).cast(),
                    &frame
                ),
                0
            );
            if let Some(output) = std::env::var_os("OFF42_AUDIT_OUTPUT") {
                let output = std::path::PathBuf::from(output);
                std::fs::create_dir_all(&output).unwrap();
                let size = GetEnhMetaFileBits(file.0, 0, std::ptr::null_mut());
                assert!(size > 0 && size < 8 * 1024 * 1024);
                let mut data = vec![0u8; size as usize];
                assert_eq!(GetEnhMetaFileBits(file.0, size, data.as_mut_ptr()), size);
                std::fs::write(output.join("pdf-vector-print.emf"), data).unwrap();
                std::fs::write(
                    output.join("pdf-vector-print-records.txt"),
                    format!("{records:?}\n"),
                )
                .unwrap();
            }
            drop(doc);
            println!("{records:?}");
            assert!(
                records.paths > 0,
                "No native vector paths in PDF print output"
            );
            assert_eq!(
                records.bitmaps, 0,
                "Opaque PDF paths were rasterized before reaching the print device"
            );
        }
    }
}
