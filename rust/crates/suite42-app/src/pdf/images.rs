//! One centered image per A4 page, in the order supplied by the caller.
mod jpeg;
mod png;

pub use jpeg::validate_jpeg_structure;

use lopdf::{dictionary, Document, Object, ObjectId, Stream};
use std::{
    fs,
    io::{ErrorKind, Read},
    path::Path,
};

const MAX_BATCH_BYTES: u64 = 256 * 1024 * 1024;
const MAX_PAGES: usize = 1000;
const MAX_ICC_BYTES: usize = 4 * 1024 * 1024;

struct Raster {
    width: u32,
    height: u32,
    orientation: u8,
    density: Option<(f64, f64)>,
    image: Stream,
}

fn check_dimensions(width: u32, height: u32, max_pixels: u64) -> Result<(), String> {
    if width == 0
        || height == 0
        || width.max(height) > img42_core::MAX_DIMENSION
        || u64::from(width) * u64::from(height) > max_pixels
    {
        return Err(format!(
            "Image dimensions exceed limits: {width} × {height}"
        ));
    }
    Ok(())
}

fn color_space(pdf: &mut Document, components: u8, icc: Option<Vec<u8>>) -> Result<Object, String> {
    use moxcms::{ColorProfile, DataColorSpace};
    let (device, model) = match components {
        1 => ("DeviceGray", DataColorSpace::Gray),
        3 => ("DeviceRGB", DataColorSpace::Rgb),
        _ => return Err("Unsupported image color model".into()),
    };
    let Some(bytes) = icc else {
        return Ok(device.into());
    };
    if bytes.len() < 132
        || bytes.len() > MAX_ICC_BYTES
        || bytes.get(36..40) != Some(b"acsp")
        || u32::from_be_bytes(bytes[..4].try_into().unwrap()) as usize != bytes.len()
    {
        return Err("Invalid or oversized ICC profile".into());
    }
    let profile =
        ColorProfile::new_from_slice(&bytes).map_err(|e| format!("Invalid ICC profile: {e}"))?;
    if profile.color_space != model {
        return Err("ICC profile is incompatible with the image color model".into());
    }
    let id = pdf.add_object(Stream::new(
        dictionary! { "N" => i64::from(components), "Alternate" => device },
        bytes,
    ));
    Ok(vec!["ICCBased".into(), id.into()].into())
}

impl Raster {
    fn add_page(self, pdf: &mut Document, parent: ObjectId) -> ObjectId {
        let (width, height) = if self.orientation >= 5 {
            (f64::from(self.height), f64::from(self.width))
        } else {
            (f64::from(self.width), f64::from(self.height))
        };
        // PDF42 uses physical proportions to select the paper, and oriented pixel dimensions to fit the image.
        let (dpi_x, dpi_y) = self.density.unwrap_or((1.0, 1.0));
        let (paper_w, paper_h) = if width * dpi_y > height * dpi_x {
            (842, 595)
        } else {
            (595, 842)
        };
        let scale = (f64::from(paper_w) / width)
            .min(f64::from(paper_h) / height)
            .min(1.0);
        let (w, h) = (width * scale, height * scale);
        let (x, y) = (
            (f64::from(paper_w) - w) / 2.0,
            (f64::from(paper_h) - h) / 2.0,
        );
        // EXIF coordinates start at the top left; PDF image placement uses bottom-left coordinates.
        let [a, b, c, d, e, f] = match self.orientation {
            2 => [-w, 0., 0., h, x + w, y],
            3 => [-w, 0., 0., -h, x + w, y + h],
            4 => [w, 0., 0., -h, x, y + h],
            5 => [0., -h, -w, 0., x + w, y + h],
            6 => [0., -h, w, 0., x, y + h],
            7 => [0., h, w, 0., x, y],
            8 => [0., h, -w, 0., x + w, y],
            _ => [w, 0., 0., h, x, y],
        };
        let image = pdf.add_object(self.image);
        let content = format!("q {a:.6} {b:.6} {c:.6} {d:.6} {e:.6} {f:.6} cm /Im Do Q\n");
        let content = pdf.add_object(Stream::new(dictionary! {}, content.into_bytes()));
        pdf.add_object(dictionary! {
            "Type" => "Page", "Parent" => parent,
            "MediaBox" => vec![0.into(), 0.into(), paper_w.into(), paper_h.into()],
            "Resources" => dictionary! { "XObject" => dictionary! { "Im" => image } },
            "Contents" => content,
        })
    }
}

fn read_image(path: &Path, remaining: &mut u64, pdf: &mut Document) -> Result<Raster, String> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    let is_png = ext.eq_ignore_ascii_case("png");
    if !is_png && !ext.eq_ignore_ascii_case("jpg") && !ext.eq_ignore_ascii_case("jpeg") {
        return Err("Expected a .png, .jpg or .jpeg image".into());
    }
    let path = suite42_core::win32_path(path).map_err(|e| e.to_string())?;
    // Opening a named pipe can block before there is a handle to inspect.
    if !fs::metadata(&path).map_err(|e| e.to_string())?.is_file() {
        return Err("Expected a regular image file".into());
    }
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    let size = file.metadata().map_err(|e| e.to_string())?;
    let limit = img42_core::MAX_FILE_BYTES.min(*remaining);
    if !size.is_file() || size.len() > limit {
        return Err(
            "Expected a regular image file within the per-file and total input limits".into(),
        );
    }
    let mut bytes = Vec::with_capacity(size.len() as usize);
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > limit {
        return Err("Image input exceeds the size limit".into());
    }
    *remaining -= bytes.len() as u64;
    if is_png {
        png::load(bytes, pdf)
    } else {
        jpeg::load(bytes, pdf)
    }
}

/// Create a new PDF from PNG and JPEG files. All inputs must succeed before anything is published.
pub fn export(inputs: &[&Path], output: &Path) -> Result<(), String> {
    if inputs.is_empty() || inputs.len() > MAX_PAGES {
        return Err(format!("Expected 1 to {MAX_PAGES} images"));
    }
    if !output
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("pdf"))
    {
        return Err("The output filename must end in .pdf".into());
    }
    let output_path = suite42_core::win32_path(output).map_err(|e| e.to_string())?;
    match fs::symlink_metadata(output_path) {
        Ok(_) => return Err(format!("Output already exists: {}", output.display())),
        Err(e) if e.kind() == ErrorKind::NotFound => (),
        Err(e) => return Err(format!("{}: {e}", output.display())),
    }
    let mut pdf = Document::with_version("1.7");
    let pages = pdf.new_object_id();
    let mut kids = Vec::with_capacity(inputs.len());
    let mut remaining = MAX_BATCH_BYTES;
    let mut stream_bytes = 0;
    for path in inputs {
        let first_object = pdf.max_id + 1;
        let raster = read_image(path, &mut remaining, &mut pdf)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        kids.push(raster.add_page(&mut pdf, pages).into());
        for (_, object) in pdf.objects.range((first_object, 0)..) {
            if let Object::Stream(stream) = object {
                stream_bytes += stream.content.len() as u64;
            }
        }
        if stream_bytes > MAX_BATCH_BYTES {
            return Err("PDF image data exceeds 256 MiB".into());
        }
    }
    pdf.objects.insert(
        pages,
        dictionary! { "Type" => "Pages", "Count" => kids.len() as i64, "Kids" => kids }.into(),
    );
    let root = pdf.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    pdf.trailer.set("Root", root);
    let mut bytes = Vec::with_capacity(stream_bytes as usize + 1024 * (inputs.len() + 1));
    pdf.save_to(&mut bytes)
        .map_err(|e| format!("Could not serialize the PDF: {e}"))?;
    suite42_core::write_new(output, &bytes).map_err(|e| format!("{}: {e}", output.display()))
}
