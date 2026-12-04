use super::*;
use image::codecs::jpeg::{JpegEncoder, PixelDensity, PixelDensityUnit};
use image::{ExtendedColorType, ImageEncoder};
use std::io::Cursor;

fn gray_jpeg(exif: Option<Vec<u8>>) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = JpegEncoder::new(&mut bytes);
    encoder.set_pixel_density(PixelDensity {
        density: (10, 20),
        unit: PixelDensityUnit::Centimeters,
    });
    if let Some(data) = exif {
        encoder.set_exif_metadata(data).unwrap();
    }
    encoder
        .encode(&[17, 71, 41, 211, 139, 59], 3, 2, ExtendedColorType::L8)
        .unwrap();
    bytes
}

#[test]
fn gray_dct_is_unchanged_and_density_is_in_dpi() {
    let bytes = gray_jpeg(None);
    let raster = load(bytes.clone(), &mut Document::new()).unwrap();
    assert_eq!(raster.image.content, bytes);
    assert_eq!(
        raster
            .image
            .dict
            .get(b"ColorSpace")
            .unwrap()
            .as_name()
            .unwrap(),
        b"DeviceGray"
    );
    assert_eq!(raster.density, Some((25.4, 50.8)));
}

#[test]
fn rgb_dct_and_embedded_icc_profile_are_preserved() {
    let profile = moxcms::ColorProfile::new_srgb().encode().unwrap();
    let mut bytes = Vec::new();
    let mut encoder = JpegEncoder::new(&mut bytes);
    encoder.set_icc_profile(profile.clone()).unwrap();
    encoder
        .encode(&[11, 80, 97, 215, 41, 50], 2, 1, ExtendedColorType::Rgb8)
        .unwrap();
    let mut pdf = Document::new();
    let raster = load(bytes.clone(), &mut pdf).unwrap();
    assert_eq!(raster.image.content, bytes);
    let space = raster
        .image
        .dict
        .get(b"ColorSpace")
        .unwrap()
        .as_array()
        .unwrap();
    assert_eq!(space[0].as_name().unwrap(), b"ICCBased");
    let icc = pdf
        .get_object(space[1].as_reference().unwrap())
        .unwrap()
        .as_stream()
        .unwrap();
    assert_eq!(icc.content, profile);
}

#[test]
fn keeps_raw_dimensions_and_dpi_axes_for_all_exif_orientations() {
    for orientation in 1..=8 {
        let field = |tag, value| exif::Field {
            tag,
            ifd_num: In::PRIMARY,
            value,
        };
        let rational = |num| Value::Rational(vec![exif::Rational { num, denom: 1 }]);
        let fields = [
            field(Tag::Orientation, Value::Short(vec![orientation])),
            field(Tag::ResolutionUnit, Value::Short(vec![2])),
            field(Tag::XResolution, rational(150)),
            field(Tag::YResolution, rational(300)),
        ];
        let mut writer = exif::experimental::Writer::new();
        for value in &fields {
            writer.push_field(value);
        }
        let mut output = Cursor::new(Vec::new());
        writer.write(&mut output, false).unwrap();
        let raster = load(gray_jpeg(Some(output.into_inner())), &mut Document::new()).unwrap();
        assert_eq!((raster.width, raster.height), (3, 2));
        assert_eq!(u16::from(raster.orientation), orientation);
        assert_eq!(raster.density, Some((150.0, 300.0)));
    }
}

#[test]
fn rejects_missing_end_marker_and_incomplete_icc() {
    let bytes = gray_jpeg(None);
    assert!(load(bytes[..bytes.len() - 2].to_vec(), &mut Document::new()).is_err());

    // An APP2 marker announces the first chunk of a two-chunk profile.
    let mut incomplete = bytes.clone();
    incomplete.splice(
        2..2,
        b"\xff\xe2\x00\x11ICC_PROFILE\x00\x01\x02x".iter().copied(),
    );
    assert!(load(incomplete, &mut Document::new())
        .err()
        .unwrap()
        .contains("ICC"));
}

#[test]
fn rejects_invalid_huffman_data_inside_a_complete_scan() {
    let mut bytes = gray_jpeg(None);
    let header = bytes.windows(2).position(|v| v == [0xff, 0xda]).unwrap() + 2;
    let length = u16::from_be_bytes([bytes[header], bytes[header + 1]]);
    bytes.truncate(header + usize::from(length));
    bytes.extend([0xff, 0x00].repeat(128));
    bytes.extend([0xff, 0xd9]);
    assert!(load(bytes, &mut Document::new()).is_err());
}
