use super::{check_dimensions, color_space, Raster, MAX_ICC_BYTES};
use exif::{In, Tag, Value};
use lopdf::{dictionary, Document, Stream};
use zune_jpeg::zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};
use zune_jpeg::JpegDecoder;

const MAX_JPEG_PIXELS: u64 = 64_000_000;

pub(super) fn load(bytes: Vec<u8>, pdf: &mut Document) -> Result<Raster, String> {
    let markers = inspect_markers(&bytes)?;
    // The image crate uses this decoder in tolerant mode. Validate the entire DCT
    // stream in strict mode before passing the original compressed bytes to PDF.
    let options = DecoderOptions::default()
        .set_strict_mode(true)
        .set_max_width(u16::MAX.into())
        .set_max_height(u16::MAX.into());
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes.as_slice()), options);
    let invalid = |e| format!("Invalid or unsupported JPEG: {e}");
    decoder.decode_headers().map_err(invalid)?;
    let info = decoder.info().ok_or("JPEG frame header is missing")?;
    let (width, height) = (u32::from(info.width), u32::from(info.height));
    check_dimensions(width, height, MAX_JPEG_PIXELS)?;
    let components = info.components;
    let color_transform = match (components, decoder.input_colorspace()) {
        (1, _) => None,
        (3, Some(ColorSpace::RGB)) => Some(0),
        (3, Some(ColorSpace::YCbCr)) => Some(1),
        (4, _) => return Err("CMYK and YCCK JPEG images are unsupported".into()),
        _ => return Err("Unsupported JPEG component color space".into()),
    };
    let (orientation, exif_density) = info
        .exif_data
        .map(exif_geometry)
        .transpose()?
        .unwrap_or((1, None));
    let density = exif_density.or(markers.density);
    // For a YCbCr photograph the decoder still reads the Huffman-coded chroma
    // blocks when producing luma. It avoids allocating a full RGB output buffer.
    if color_transform != Some(0) {
        decoder.set_options(options.jpeg_set_out_colorspace(ColorSpace::Luma));
    }
    decoder.decode().map_err(invalid)?;
    let icc = decoder.icc_profile();
    if markers.icc_bytes != 0 && icc.is_none() {
        return Err("Invalid or incomplete JPEG ICC profile".into());
    }
    let mut dictionary = dictionary! {
        "Type" => "XObject", "Subtype" => "Image", "Width" => i64::from(width),
        "Height" => i64::from(height), "BitsPerComponent" => 8, "Filter" => "DCTDecode",
        "ColorSpace" => color_space(pdf, components, icc)?,
    };
    if let Some(transform) = color_transform {
        dictionary.set("DecodeParms", dictionary! { "ColorTransform" => transform });
    }
    Ok(Raster {
        width,
        height,
        orientation,
        density,
        image: Stream::new(dictionary, bytes),
    })
}

pub(super) fn exif_geometry(data: impl Into<Vec<u8>>) -> Result<(u8, Option<(f64, f64)>), String> {
    let data = exif::Reader::new()
        .read_raw(data.into())
        .map_err(|e| format!("Invalid EXIF metadata: {e}"))?;
    let orientation = data
        .get_field(Tag::Orientation, In::PRIMARY)
        .and_then(|field| field.value.get_uint(0))
        .filter(|v| (1..=8).contains(v))
        .unwrap_or(1) as u8;
    Ok((orientation, exif_density(&data)))
}

fn exif_density(data: &exif::Exif) -> Option<(f64, f64)> {
    let resolution = |tag| match &data.get_field(tag, In::PRIMARY)?.value {
        Value::Rational(values) => values
            .first()
            .filter(|r| r.num != 0 && r.denom != 0)
            .map(|r| r.to_f64()),
        _ => None,
    };
    let unit = data
        .get_field(Tag::ResolutionUnit, In::PRIMARY)
        .and_then(|field| field.value.get_uint(0))
        .unwrap_or(2);
    let to_inches = match unit {
        2 => 1.0,
        3 => 2.54,
        _ => return None,
    };
    Some((
        resolution(Tag::XResolution)? * to_inches,
        resolution(Tag::YResolution)? * to_inches,
    ))
}

#[derive(Default)]
struct Markers {
    density: Option<(f64, f64)>,
    icc_bytes: usize,
}

fn inspect_markers(bytes: &[u8]) -> Result<Markers, String> {
    let mut markers = Markers::default();
    visit_segments(bytes, |marker, payload| {
        match marker {
            0xe0 if payload.starts_with(b"JFIF\0") => {
                let fields = payload.get(7..12).ok_or("Truncated JPEG JFIF density")?;
                let x = u16::from_be_bytes([fields[1], fields[2]]);
                let y = u16::from_be_bytes([fields[3], fields[4]]);
                let to_inches = match fields[0] {
                    1 => 1.0,
                    2 => 2.54,
                    _ => return Ok(()),
                };
                if x != 0 && y != 0 {
                    markers.density = Some((f64::from(x) * to_inches, f64::from(y) * to_inches));
                }
            }
            0xe2 if payload.starts_with(b"ICC_PROFILE\0") => {
                if payload.len() <= 14 {
                    return Err("Empty JPEG ICC profile chunk".into());
                }
                markers.icc_bytes += payload.len() - 14;
                if markers.icc_bytes > MAX_ICC_BYTES {
                    return Err("JPEG ICC profile is too large".into());
                }
            }
            _ => (),
        }
        Ok(())
    })?;
    Ok(markers)
}

/// Check that the main JPEG scan ends, regardless of its color model or any bytes after EOI.
/// JPEG decoders may tolerate a missing end marker, and an EXIF thumbnail can contain its own EOI.
pub fn validate_jpeg_structure(bytes: &[u8]) -> Result<(), String> {
    visit_segments(bytes, |_, _| Ok(()))
}

fn visit_segments(
    bytes: &[u8],
    mut visit: impl FnMut(u8, &[u8]) -> Result<(), String>,
) -> Result<(), String> {
    let mut rest = bytes
        .strip_prefix(&[0xff, 0xd8])
        .ok_or("Missing JPEG start marker")?;
    let mut had_scan = false;
    loop {
        rest = rest.strip_prefix(&[0xff]).ok_or("Missing JPEG marker")?;
        while let Some(after_fill) = rest.strip_prefix(&[0xff]) {
            rest = after_fill;
        }
        let (&marker, segment) = rest.split_first().ok_or("Truncated JPEG marker")?;
        if marker == 0xd9 && had_scan {
            return Ok(());
        }
        let size = segment.get(..2).ok_or("Truncated JPEG segment length")?;
        let length = usize::from(u16::from_be_bytes([size[0], size[1]]));
        let payload = segment
            .get(2..length)
            .ok_or("Invalid JPEG segment length")?;
        rest = &segment[length..];
        visit(marker, payload)?;
        if marker == 0xda {
            rest = after_scan(rest)?;
            had_scan = true;
        }
    }
}

fn after_scan(bytes: &[u8]) -> Result<&[u8], String> {
    let mut rest = bytes;
    loop {
        let start = rest
            .iter()
            .position(|&b| b == 0xff)
            .ok_or("JPEG scan has no end marker")?;
        let marker = &rest[start..];
        let code = marker
            .iter()
            .position(|&b| b != 0xff)
            .ok_or("Truncated JPEG scan marker")?;
        match marker[code] {
            0x00 | 0xd0..=0xd7 => rest = &marker[code + 1..], // escaped data or restart marker
            _ if bytes.len() == marker.len() => {
                return Err("JPEG scan contains no image data".into())
            }
            _ => return Ok(marker),
        }
    }
}

#[cfg(test)]
#[path = "jpeg_tests.rs"]
mod tests;
