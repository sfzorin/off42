mod common;

use common::{run, success};
use image::{Rgba, RgbaImage};
use lopdf::{content::Content, Document, Object, Stream};
use std::{fs, path::Path};

// Four colored quadrants, 120 × 60 px. The PNG has pHYs equivalent to 300 × 75 DPI;
// the JPEG has a unitless JFIF density and one EXIF orientation entry.
const JPEG: &[u8] = include_bytes!("fixtures/images/quadrants.jpg");
const DPI_PNG: &[u8] = include_bytes!("fixtures/images/asymmetric-dpi.png");
const PORTRAIT: [f32; 2] = [595., 842.];
const LANDSCAPE: [f32; 2] = [842., 595.];

struct Painted<'a> {
    page: [f32; 2],
    transform: [f32; 6],
    stream: &'a Stream,
}

fn numbers<const N: usize>(operands: &[Object]) -> [f32; N] {
    assert_eq!(operands.len(), N);
    std::array::from_fn(|i| operands[i].as_float().unwrap())
}

// Substitute the inner image coordinates into the active PDF transformation matrix.
fn concatenate([a, b, c, d, e, f]: [f32; 6], [g, h, i, j, k, l]: [f32; 6]) -> [f32; 6] {
    [
        a * g + c * h,
        b * g + d * h,
        a * i + c * j,
        b * i + d * j,
        a * k + c * l + e,
        b * k + d * l + f,
    ]
}

fn painted(doc: &Document, number: u32) -> Painted<'_> {
    let id = doc.get_pages()[&number];
    let page = doc.get_dictionary(id).unwrap();
    let [x, y, w, h] = numbers(page.get(b"MediaBox").unwrap().as_array().unwrap());
    assert_eq!([x, y], [0., 0.]);
    let (direct, refs) = doc.get_page_resources(id).unwrap();
    let resources = direct
        .or_else(|| refs.first().and_then(|r| doc.get_dictionary(*r).ok()))
        .unwrap();
    let objects = doc.get_dict_in_dict(resources, b"XObject").unwrap();
    let mut current = [1., 0., 0., 1., 0., 0.];
    let mut stack = Vec::new();
    let mut paints = Vec::new();
    for op in Content::decode(&doc.get_page_content(id))
        .unwrap()
        .operations
    {
        match op.operator.as_str() {
            "q" => stack.push(current),
            "Q" => current = stack.pop().unwrap(),
            "cm" => current = concatenate(current, numbers(&op.operands)),
            "Do" => {
                let key = op.operands[0].as_name().unwrap();
                let stream = doc
                    .dereference(objects.get(key).unwrap())
                    .unwrap()
                    .1
                    .as_stream()
                    .unwrap();
                assert_eq!(
                    stream.dict.get(b"Subtype").unwrap().as_name().unwrap(),
                    b"Image"
                );
                paints.push((current, stream));
            }
            _ => {}
        }
    }
    let [(transform, stream)] = paints.as_slice() else {
        panic!("page {number} should paint one input image")
    };
    Painted {
        page: [w, h],
        transform: *transform,
        stream,
    }
}

fn near(actual: [f32; 2], expected: [f32; 2]) {
    for (a, e) in actual.into_iter().zip(expected) {
        assert!(
            (a - e).abs() < 0.02,
            "expected {expected:?}, got {actual:?}"
        );
    }
}

impl Painted<'_> {
    fn point(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        let [a, b, c, d, e, f] = self.transform;
        [a * x + c * y + e, b * x + d * y + f]
    }

    fn assert_jpeg(&self, source: &[u8]) {
        assert!(self
            .stream
            .filters()
            .unwrap()
            .contains(&b"DCTDecode".as_slice()));
        assert_eq!(self.stream.content, source, "JPEG codestream was modified");
    }
}

fn rgba_fixture(path: &Path) {
    let colors = [
        [230, 50, 80, 0],
        [30, 195, 75, 128],
        [45, 80, 200, 255],
        [240, 175, 40, 64],
    ];
    RgbaImage::from_fn(24, 12, |x, y| {
        Rgba(colors[usize::from(x >= 12) + 2 * usize::from(y >= 6)])
    })
    .save(path)
    .unwrap();
}

#[test]
fn from_images_preserves_order_repeats_resolution_and_physical_page_orientation() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(dir.join("large photo.jpg"), JPEG).unwrap();
    fs::write(dir.join("density.png"), DPI_PNG).unwrap();
    RgbaImage::from_pixel(1600, 80, Rgba([5, 30, 140, 255]))
        .save(dir.join("wide.png"))
        .unwrap();
    success(
        dir,
        &[
            "pdf",
            "from-images",
            "pages.pdf",
            "density.png",
            "large photo.jpg",
            "wide.png",
            "density.png",
        ],
        None,
    );
    let doc = Document::load(dir.join("pages.pdf")).unwrap();
    assert_eq!(doc.get_pages().len(), 4);
    for n in [1, 4] {
        let image = painted(&doc, n);
        near(image.page, PORTRAIT);
        near(image.point([0., 0.]), [237.5, 391.]);
        near(image.point([1., 1.]), [357.5, 451.]);
    }
    let image = painted(&doc, 2);
    near(image.page, LANDSCAPE);
    near(image.point([0., 0.]), [361., 267.5]);
    near(image.point([1., 1.]), [481., 327.5]);
    image.assert_jpeg(JPEG);
    let wide = painted(&doc, 3);
    near(wide.page, LANDSCAPE);
    near(wide.point([0., 0.]), [0., 276.45]);
    near(wide.point([1., 1.]), [842., 318.55]);
    assert_eq!(
        wide.stream.dict.get(b"Width").unwrap().as_i64().unwrap(),
        1600
    );
    assert_eq!(
        wide.stream.dict.get(b"Height").unwrap().as_i64().unwrap(),
        80
    );
    assert_eq!(fs::read(dir.join("density.png")).unwrap(), DPI_PNG);
    assert_eq!(fs::read(dir.join("large photo.jpg")).unwrap(), JPEG);
}

fn oriented_jpeg(orientation: u8) -> Vec<u8> {
    let entry = [1, 18, 0, 3, 0, 0, 0, 1, 0, 1, 0, 0]; // TIFF big-endian orientation SHORT with value 1.
    let offset = JPEG.windows(entry.len()).position(|b| b == entry).unwrap() + 9;
    let mut bytes = JPEG.to_vec();
    bytes[offset] = orientation;
    bytes
}

#[test]
fn jpeg_density_selects_the_page_independently_of_the_placed_raster() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let jfif = JPEG.windows(5).position(|b| b == b"JFIF\0").unwrap();
    for (name, orientation, unit, x, y, page) in [
        ("unitless", 1, 0, 300u16, 75u16, LANDSCAPE),
        ("physical-square", 1, 1, 150, 75, PORTRAIT),
        ("portrait", 1, 1, 300, 75, PORTRAIT),
        ("rotated-portrait-on-landscape", 6, 1, 75, 300, LANDSCAPE),
    ] {
        let mut source = oriented_jpeg(orientation);
        source[jfif + 7] = unit;
        source[jfif + 8..jfif + 10].copy_from_slice(&x.to_be_bytes());
        source[jfif + 10..jfif + 12].copy_from_slice(&y.to_be_bytes());
        fs::write(dir.join("density.jpg"), &source).unwrap();
        let out = format!("{name}.pdf");
        success(dir, &["pdf", "from-images", &out, "density.jpg"], None);
        let doc = Document::load(dir.join(out)).unwrap();
        let image = painted(&doc, 1);
        near(image.page, page);
        let [a, b, c, d, _, _] = image.transform;
        near([a.hypot(b), c.hypot(d)], [120., 60.]);
        near(image.point([0.5, 0.5]), [page[0] / 2., page[1] / 2.]);
        image.assert_jpeg(&source);
    }
}

#[test]
fn convert_preserves_the_jpeg_and_applies_all_exif_orientations() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    // Expected target positions for the source's TL, TR, BL and BR, respectively.
    let orders = [
        [0, 1, 2, 3],
        [1, 0, 3, 2],
        [3, 2, 1, 0],
        [2, 3, 0, 1],
        [0, 2, 1, 3],
        [1, 3, 0, 2],
        [3, 1, 2, 0],
        [2, 0, 3, 1],
    ];
    for (index, order) in orders.iter().enumerate() {
        let source = oriented_jpeg((index + 1) as u8);
        fs::write(dir.join("image.jpeg"), &source).unwrap();
        let output = format!("oriented-{}.pdf", index + 1);
        success(dir, &["convert", "image.jpeg", &output], None);
        let doc = Document::load(dir.join(output)).unwrap();
        assert_eq!(doc.get_pages().len(), 1);
        let image = painted(&doc, 1);
        let (page, [w, h]) = if index < 4 {
            (LANDSCAPE, [120., 60.])
        } else {
            (PORTRAIT, [60., 120.])
        };
        near(image.page, page);
        let (x, y) = ((page[0] - w) / 2., (page[1] - h) / 2.);
        let corners = [[x, y + h], [x + w, y + h], [x, y], [x + w, y]];
        for (src, target) in [[0., 1.], [1., 1.], [0., 0.], [1., 0.]]
            .into_iter()
            .zip(order)
        {
            near(image.point(src), corners[*target]);
        }
        image.assert_jpeg(&source);
        assert_eq!(fs::read(dir.join("image.jpeg")).unwrap(), source);
    }
}

#[test]
fn png_alpha_keeps_the_expected_colors_against_white() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let src = dir.join("semi-transparent.png");
    rgba_fixture(&src);
    let original = fs::read(&src).unwrap();
    success(dir, &["convert", "semi-transparent.png", "one.pdf"], None);
    let doc = Document::load(dir.join("one.pdf")).unwrap();
    assert_eq!(doc.get_pages().len(), 1);
    let image = painted(&doc, 1);
    near(image.page, LANDSCAPE);
    near(image.point([0., 0.]), [409., 291.5]);
    near(image.point([1., 1.]), [433., 303.5]);
    let stream = image.stream;
    let rgb = if stream
        .filters()
        .unwrap_or_default()
        .contains(&b"DCTDecode".as_slice())
    {
        image::load_from_memory(&stream.content)
            .unwrap()
            .to_rgb8()
            .into_raw()
    } else {
        stream.get_plain_content().unwrap()
    };
    assert_eq!(rgb.len(), 24 * 12 * 3);
    let alpha = stream.dict.get(b"SMask").ok().map(|m| {
        doc.dereference(m)
            .unwrap()
            .1
            .as_stream()
            .unwrap()
            .get_plain_content()
            .unwrap()
    });
    if let Some(a) = &alpha {
        assert_eq!(a.len(), 24 * 12);
    }
    for ((x, y), expected) in [
        ((6, 3), [255, 255, 255]),
        ((18, 3), [142, 225, 165]),
        ((6, 9), [45, 80, 200]),
        ((18, 9), [251, 235, 201]),
    ] {
        let index = y * 24 + x;
        let a = alpha.as_ref().map_or(255, |m| u32::from(m[index]));
        for c in 0..3 {
            let blended = (u32::from(rgb[index * 3 + c]) * a + 255 * (255 - a) + 127) / 255;
            assert!(
                blended.abs_diff(expected[c]) <= 2,
                "pixel {x},{y}: channel {c}: {blended}, expected {}",
                expected[c]
            );
        }
    }
    assert_eq!(fs::read(src).unwrap(), original);
}

#[test]
fn a_bad_later_input_and_existing_destinations_leave_files_intact() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    fs::write(dir.join("good.jpeg"), JPEG).unwrap();
    fs::write(dir.join("truncated.png"), &DPI_PNG[..35]).unwrap();
    let result = run(
        dir,
        &[
            "pdf",
            "from-images",
            "partial.pdf",
            "good.jpeg",
            "truncated.png",
        ],
        None,
    );
    assert!(!result.status.success());
    assert!(!dir.join("partial.pdf").exists());
    for args in [
        vec!["convert", "good.jpeg", "existing.pdf"],
        vec![
            "pdf",
            "from-images",
            "existing.pdf",
            "good.jpeg",
            "good.jpeg",
        ],
    ] {
        fs::write(dir.join("existing.pdf"), b"preserve previous contents").unwrap();
        let result = run(dir, &args, None);
        assert!(
            !result.status.success(),
            "{args:?} unexpectedly overwrote the file"
        );
        assert_eq!(
            fs::read(dir.join("existing.pdf")).unwrap(),
            b"preserve previous contents"
        );
    }
    assert_eq!(fs::read(dir.join("good.jpeg")).unwrap(), JPEG);
}
