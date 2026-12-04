//! Preserve straight color samples and alpha as separate PDF images, including 16-bit samples.
use super::{check_dimensions, color_space, jpeg::exif_geometry, Raster, MAX_ICC_BYTES};
use ::png::{
    ColorType, DecodeOptions, Decoder, Info, ScaledFloat, SrgbRenderingIntent, Transformations,
    Unit,
};
use lopdf::{dictionary, Document, Object, Stream};
use moxcms::{Chromaticity, ColorPrimaries, ColorProfile, ToneReprCurve};
use std::{collections::HashSet, io::Cursor};

// The PNG decoder deliberately ignores malformed ancillary chunks. Track those that affect
// appearance so a broken profile, transparency or geometry cannot silently disappear.
fn metadata_chunks(bytes: &[u8]) -> Result<HashSet<[u8; 4]>, String> {
    let mut rest = bytes
        .strip_prefix(b"\x89PNG\r\n\x1a\n")
        .ok_or("Invalid PNG signature")?;
    let mut found = HashSet::new();
    let mut seen_pixels = false;
    while rest.len() >= 12 {
        let len = u32::from_be_bytes(rest[..4].try_into().unwrap()) as usize;
        let tag: [u8; 4] = rest[4..8].try_into().unwrap();
        if len > rest.len() - 12 {
            return Err("Truncated PNG chunk".into());
        }
        rest = &rest[12 + len..];
        match &tag {
            b"acTL" | b"fcTL" | b"fdAT" => return Err("Animated PNG is unsupported".into()),
            b"cICP" | b"mDCV" | b"cLLI" => {
                return Err("PNG video/HDR color metadata is unsupported".into())
            }
            b"iCCP" | b"sRGB" | b"gAMA" | b"cHRM" | b"pHYs" | b"tRNS" | b"eXIf" => {
                if (seen_pixels && &tag != b"eXIf") || !found.insert(tag) {
                    return Err(format!(
                        "Invalid or duplicate PNG {} chunk",
                        String::from_utf8_lossy(&tag)
                    ));
                }
            }
            b"IDAT" => seen_pixels = true,
            b"IHDR" | b"PLTE" => (),
            b"IEND" if rest.is_empty() => return Ok(found),
            b"IEND" => return Err("Trailing data after PNG IEND".into()),
            _ if tag[0].is_ascii_uppercase() => return Err("Unsupported critical PNG chunk".into()),
            _ => (),
        }
    }
    Err("Missing PNG IEND".into())
}

fn chromaticity((x, y): (ScaledFloat, ScaledFloat)) -> Result<Chromaticity, String> {
    if y.into_scaled() == 0 || u64::from(x.into_scaled()) + u64::from(y.into_scaled()) > 100_000 {
        return Err("Invalid PNG chromaticity".into());
    }
    Ok(Chromaticity::new(x.into_value(), y.into_value()))
}

fn png_color_space(info: &Info, components: u8, pdf: &mut Document) -> Result<Object, String> {
    if let Some(icc) = &info.icc_profile {
        if info.srgb.is_some() || icc.len() > MAX_ICC_BYTES {
            return Err("Conflicting or oversized PNG color profile".into());
        }
        return color_space(pdf, components, Some(icc.to_vec()));
    }
    if info.srgb.is_none() && info.gama_chunk.is_none() && info.chrm_chunk.is_none() {
        return color_space(pdf, components, None);
    }
    // sRGB specifies the piecewise transfer curve and primaries, and takes precedence over its fallback chunks.
    let mut profile = ColorProfile::new_srgb();
    if components == 1 {
        let mut gray = ColorProfile::new_gray_with_gamma(2.2);
        gray.gray_trc = profile.red_trc;
        profile = gray;
    }
    if info.srgb.is_none() {
        profile.description = None;
        profile.cicp = None;
        if let Some(gamma) = info.gama_chunk {
            let exponent = 1.0 / gamma.into_value();
            if !(0.0001..32768.).contains(&exponent) {
                return Err("Unsupported PNG gamma".into());
            }
            let trc = Some(ToneReprCurve::Parametric(vec![exponent]));
            if components == 1 {
                profile.gray_trc = trc;
            } else {
                profile.red_trc = trc.clone();
                profile.green_trc = trc.clone();
                profile.blue_trc = trc;
            }
        }
        if let Some(c) = info.chrm_chunk {
            let white = chromaticity(c.white)?;
            profile.media_white_point = Some(white.to_xyzd());
            if components == 3 {
                let primaries = ColorPrimaries {
                    red: chromaticity(c.red)?,
                    green: chromaticity(c.green)?,
                    blue: chromaticity(c.blue)?,
                };
                let matrix = primaries.transform_to_xyz_d(white);
                if !matrix
                    .determinant()
                    .is_some_and(|d| d.is_finite() && d.abs() > 1e-10)
                {
                    return Err("Degenerate PNG color primaries".into());
                }
                profile.update_rgb_colorimetry(white.to_xyyb(), primaries);
            }
        }
    }
    color_space(
        pdf,
        components,
        Some(
            profile
                .encode()
                .map_err(|e| format!("Could not encode PNG color profile: {e}"))?,
        ),
    )
}

pub(super) fn load(bytes: Vec<u8>, pdf: &mut Document) -> Result<Raster, String> {
    let chunks = metadata_chunks(&bytes)?;
    let mut options = DecodeOptions::default();
    options.set_ignore_checksums(false);
    options.set_skip_ancillary_crc_failures(false);
    options.set_ignore_text_chunk(true);
    let mut decoder = Decoder::new_with_options(Cursor::new(bytes), options);
    decoder.set_limits(::png::Limits {
        bytes: 16 * 1024 * 1024,
    });
    decoder.set_transformations(Transformations::EXPAND);
    let invalid = |e| format!("Invalid PNG: {e}");
    let header = decoder.read_header_info().map_err(invalid)?;
    let (width, height) = (header.width, header.height);
    check_dimensions(width, height, img42_core::MAX_PIXELS)?;
    let mut reader = decoder.read_info().map_err(invalid)?;
    let mut pixels = vec![
        0;
        reader
            .output_buffer_size()
            .ok_or("PNG samples exceed limits")?
    ];
    let frame = reader.next_frame(&mut pixels).map_err(invalid)?;
    reader.finish().map_err(invalid)?;
    let info = reader.info();
    for (tag, present) in [
        (*b"iCCP", info.icc_profile.is_some()),
        (*b"sRGB", info.srgb.is_some()),
        (*b"gAMA", info.gama_chunk.is_some()),
        (*b"cHRM", info.chrm_chunk.is_some()),
        (*b"pHYs", info.pixel_dims.is_some()),
        (*b"tRNS", info.trns.is_some()),
        (*b"eXIf", info.exif_metadata.is_some()),
    ] {
        if chunks.contains(&tag) != present {
            return Err(format!(
                "Invalid PNG {} chunk",
                String::from_utf8_lossy(&tag)
            ));
        }
    }
    let (orientation, exif_dpi) = info
        .exif_metadata
        .as_deref()
        .map(exif_geometry)
        .transpose()?
        .unwrap_or((1, None));
    let density = exif_dpi.or_else(|| {
        info.pixel_dims
            .filter(|p| p.unit == Unit::Meter && p.xppu != 0 && p.yppu != 0)
            .map(|p| (f64::from(p.xppu) * 0.0254, f64::from(p.yppu) * 0.0254))
    });
    let (components, alpha) = match frame.color_type {
        ColorType::Grayscale => (1, false),
        ColorType::GrayscaleAlpha => (1, true),
        ColorType::Rgb => (3, false),
        ColorType::Rgba => (3, true),
        ColorType::Indexed => return Err("Could not expand PNG palette".into()),
    };
    let bits = frame.bit_depth as u8;
    let color = png_color_space(info, components, pdf)?;
    let mut dict = dictionary! {
        "Type"=>"XObject", "Subtype"=>"Image", "Width"=> i64::from(width), "Height"=>i64::from(height),
        "BitsPerComponent"=>i64::from(bits), "ColorSpace"=>color,
    };
    if let Some(intent) = info.srgb {
        dict.set(
            "Intent",
            match intent {
                SrgbRenderingIntent::Perceptual => "Perceptual",
                SrgbRenderingIntent::RelativeColorimetric => "RelativeColorimetric",
                SrgbRenderingIntent::Saturation => "Saturation",
                SrgbRenderingIntent::AbsoluteColorimetric => "AbsoluteColorimetric",
            },
        );
    }
    drop(reader);
    if alpha {
        let sample = usize::from(bits / 8);
        let color_bytes = usize::from(components) * sample;
        let stride = color_bytes + sample;
        let count = pixels.len() / stride;
        let mut mask = Vec::with_capacity(count * sample);
        for i in 0..count {
            let start = i * stride;
            mask.extend_from_slice(&pixels[start + color_bytes..start + stride]);
            pixels.copy_within(start..start + color_bytes, i * color_bytes);
        }
        pixels.truncate(count * color_bytes);
        let mut mask = Stream::new(
            dictionary! {
                "Type"=>"XObject", "Subtype"=>"Image", "Width"=> i64::from(width), "Height"=>i64::from(height),
                "BitsPerComponent"=>i64::from(bits), "ColorSpace"=>"DeviceGray",
            },
            mask,
        );
        mask.compress().map_err(|e| e.to_string())?;
        dict.set("SMask", pdf.add_object(mask));
    }
    let mut image = Stream::new(dict, pixels);
    image.compress().map_err(|e| e.to_string())?;
    image.content.shrink_to_fit();
    Ok(Raster {
        width,
        height,
        orientation,
        density,
        image,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode(info: Info<'_>, samples: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut writer = ::png::Encoder::with_info(&mut bytes, info)
            .unwrap()
            .write_header()
            .unwrap();
        writer.write_image_data(samples).unwrap();
        writer.finish().unwrap();
        bytes
    }

    #[test]
    fn rgba16_keeps_straight_big_endian_color_and_alpha_samples() {
        let mut info = Info::with_size(2, 1);
        info.color_type = ColorType::Rgba;
        info.bit_depth = ::png::BitDepth::Sixteen;
        let bytes = encode(
            info,
            &[
                0x10, 1, 0x20, 2, 0x30, 3, 0, 0, 0x10, 4, 0x20, 5, 0x30, 6, 0x80, 7,
            ],
        );
        let mut pdf = Document::new();
        let image = load(bytes, &mut pdf).unwrap().image;
        let mask = pdf
            .get_object(image.dict.get(b"SMask").unwrap().as_reference().unwrap())
            .unwrap()
            .as_stream()
            .unwrap();
        for stream in [&image, mask] {
            assert_eq!(
                stream
                    .dict
                    .get(b"BitsPerComponent")
                    .unwrap()
                    .as_i64()
                    .unwrap(),
                16
            );
        }
        assert_eq!(
            image.get_plain_content().unwrap(),
            [0x10, 1, 0x20, 2, 0x30, 3, 0x10, 4, 0x20, 5, 0x30, 6]
        );
        assert_eq!(mask.get_plain_content().unwrap(), [0, 0, 0x80, 7]);
    }

    #[test]
    fn gamma_and_chromaticities_describe_linear_display_p3_samples() {
        let mut info = Info::with_size(1, 1);
        info.color_type = ColorType::Rgb;
        info.source_gamma = Some(ScaledFloat::from_scaled(100_000));
        info.source_chromaticities = Some(::png::SourceChromaticities::new(
            (0.3127, 0.329),
            (0.68, 0.32),
            (0.265, 0.69),
            (0.15, 0.06),
        ));
        let mut pdf = Document::new();
        let image = load(encode(info, &[128, 0, 0]), &mut pdf).unwrap().image;
        let space = image.dict.get(b"ColorSpace").unwrap().as_array().unwrap();
        let icc = pdf
            .get_object(space[1].as_reference().unwrap())
            .unwrap()
            .as_stream()
            .unwrap();
        let color = ColorProfile::new_from_slice(&icc.content).unwrap();
        let linear = color.red_trc.unwrap().make_linear_evaluator().unwrap();
        assert!((linear.evaluate_value(0.5) - 0.5).abs() < 0.0001);
        let red = ColorProfile::new_display_p3().red_colorant;
        assert!((color.red_colorant.x - red.x).abs() < 0.001);
        assert!((color.red_colorant.y - red.y).abs() < 0.001);
    }

    #[test]
    fn identical_pixels_keep_their_individual_embedded_profiles() {
        let mut pdf = Document::new();
        let mut profiles = Vec::new();
        for source in [ColorProfile::new_srgb(), ColorProfile::new_display_p3()] {
            let original = source.encode().unwrap();
            let mut info = Info::with_size(1, 1);
            info.color_type = ColorType::Rgb;
            info.icc_profile = Some(original.clone().into());
            let image = load(encode(info, &[217, 42, 19]), &mut pdf).unwrap().image;
            let space = image.dict.get(b"ColorSpace").unwrap().as_array().unwrap();
            assert_eq!(space[0].as_name().unwrap(), b"ICCBased");
            profiles.push((space[1].as_reference().unwrap(), original));
        }
        for (id, original) in profiles {
            let icc = pdf.get_object(id).unwrap().as_stream().unwrap();
            assert_eq!(icc.dict.get(b"N").unwrap().as_i64().unwrap(), 3);
            assert_eq!(icc.get_plain_content().unwrap(), original);
        }
    }
}
