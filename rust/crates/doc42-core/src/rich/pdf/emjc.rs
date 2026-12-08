//! Apple's `emjc` glyph images (the `sbix` strikes of Apple Color Emoji on iOS 27 and later): a 16-byte header
//! (`emj1`, a version, an unknown word, the width, the height and an appendix length, all little-endian), then one
//! LZFSE stream holding the alpha plane, a filter byte per row, three residual bytes per pixel and the appendix.
//!
//! The colour of each pixel is kept in a reversible YCoCg-R-like space (`base`, `p`, `q`), predicted per row from
//! its decoded neighbours (none, left-or-upper by gradient, left, upper, or their average) and stored as a zigzag
//! residual; the appendix raises the residual range of single components by multiples of 128. The layout follows
//! the public descriptions of the format (cc4966's emjc-decoder and PoomSmart's EmojiFonts); this decoder is written
//! from them, not from Apple's code.
//!
//! Colours that are never brighter than their alpha are taken as premultiplied and divided by it; others are kept.

/// The header's length in bytes.
const HEADER: usize = 16;

/// The size and straight (not premultiplied) RGBA pixels of an `emjc` image; None when it is not one or is damaged.
pub(crate) fn decode(data: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    if data.len() < HEADER || &data[..4] != b"emj1" {
        return None;
    }
    let word = |at: usize| usize::from(u16::from_le_bytes([data[at], data[at + 1]]));
    let (width, height, appendix_length) = (word(8), word(10), word(12));
    let pixels = width.checked_mul(height)?;
    if pixels == 0 || pixels > 4096 * 4096 {
        return None;
    }
    let colours = pixels * 3;
    let expected = pixels + height + colours + appendix_length;
    let mut planes = Vec::with_capacity(expected);
    lzfse_rust::decode_bytes(&data[HEADER..], &mut planes).ok()?;
    if planes.len() != expected {
        return None;
    }
    let (alpha, rest) = planes.split_at(pixels);
    let (filters, rest) = rest.split_at(height);
    let (residuals, appendix) = rest.split_at(colours);
    // The appendix: each byte skips its high six bits' worth of components, then gives the next one an offset of
    // 128 times its low two bits.
    let mut values = vec![0i32; colours];
    let mut at = 0usize;
    for byte in appendix {
        at += usize::from(byte >> 2);
        if at >= colours {
            break;
        }
        values[at] = 128 * i32::from(byte & 3);
        at += 1;
    }
    let mut rgba = vec![0u8; pixels * 4];
    for y in 0..height {
        for x in 0..width {
            let i = y * width + x;
            for c in 0..3 {
                let (v, offset) = (i32::from(residuals[i * 3 + c]), values[i * 3 + c]);
                values[i * 3 + c] = if v & 1 != 0 { -(v >> 1) - offset } else { (v >> 1) + offset };
            }
            let left = |c: usize| values[(i - 1) * 3 + c];
            let upper = |c: usize| values[(i - width) * 3 + c];
            let prediction: [i32; 3] = match filters[y] {
                1 if x > 0 && y > 0 => {
                    let corner = values[(i - width - 1) * 3];
                    if (left(0) - corner).abs() < (upper(0) - corner).abs() {
                        [upper(0), upper(1), upper(2)]
                    } else {
                        [left(0), left(1), left(2)]
                    }
                }
                4 if x > 0 && y > 0 => [0, 1, 2].map(|c| average(left(c), upper(c))),
                1 | 2 | 4 if x > 0 => [left(0), left(1), left(2)],
                1 | 3 | 4 if y > 0 => [upper(0), upper(1), upper(2)],
                0..=4 => [0; 3],
                _ => return None,
            };
            for c in 0..3 {
                values[i * 3 + c] += prediction[c];
            }
            let [r, g, b] = inverse(values[i * 3], values[i * 3 + 1], values[i * 3 + 2]);
            rgba[i * 4..i * 4 + 4].copy_from_slice(&[r, g, b, alpha[i]]);
        }
    }
    unpremultiply(&mut rgba);
    Some((width as u32, height as u32, rgba))
}

/// The average predictor: (left + upper + 1) / 2, rounded towards zero.
fn average(left: i32, upper: i32) -> i32 {
    (left + upper + 1) / 2
}

/// Red, green and blue from `base`, `p` and `q` (divisions round towards zero), each reduced modulo 257.
fn inverse(base: i32, p: i32, q: i32) -> [u8; 3] {
    let (r, g, b) = match (p < 0, q < 0) {
        (true, true) => (base + p / 2 - (q + 1) / 2, base + q / 2, base - (p + 1) / 2 - (q + 1) / 2),
        (true, false) => (base + p / 2 - q / 2, base + (q + 1) / 2, base - (p + 1) / 2 - q / 2),
        (false, true) => (base + (p + 1) / 2 - (q + 1) / 2, base + q / 2, base - p / 2 - (q + 1) / 2),
        (false, false) => (base + (p + 1) / 2 - q / 2, base + (q + 1) / 2, base - p / 2 - q / 2),
    };
    // As the reference decoders store it: the remainder (made positive) truncated to a byte.
    let byte = |v: i32| (if v < 0 { v % 257 + 257 } else { v % 257 }) as u8;
    [byte(r), byte(g), byte(b)]
}

/// Divides premultiplied colours by their alpha: only when some pixel is translucent and no colour is brighter than
/// its alpha (straight colours on soft edges almost always are).
fn unpremultiply(rgba: &mut [u8]) {
    let translucent = rgba.chunks(4).any(|p| p[3] < 255);
    let premultiplied = rgba.chunks(4).all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]);
    if !translucent || !premultiplied {
        return;
    }
    for p in rgba.chunks_mut(4) {
        let a = u32::from(p[3]);
        if a == 0 || a == 255 {
            continue;
        }
        for c in &mut p[..3] {
            *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
        }
    }
}

/// An `emjc` image as PNG (for the PDF and the drawn glyph pictures, which read PNG and JPEG).
pub(crate) fn png(data: &[u8]) -> Option<Vec<u8>> {
    let (width, height, rgba) = decode(data)?;
    let picture = image::RgbaImage::from_raw(width, height, rgba)?;
    let mut out = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The forward colour transform: the `base`, `p` and `q` that [`inverse`] turns into red, green and blue
    /// (found near `p` = r - b, `q` = g - b - p / 2 and `base` = g - q / 2, as the inverse's rounding asks).
    fn forward(r: i32, g: i32, b: i32) -> [i32; 3] {
        let want = [r as u8, g as u8, b as u8];
        for p in [r - b, r - b - 1, r - b + 1] {
            for dq in -2..=2 {
                let q = g - b - p / 2 + dq;
                for db in -2..=2 {
                    let base = g - q / 2 + db;
                    if inverse(base, p, q) == want && (0..=255).contains(&base) {
                        return [base, p, q];
                    }
                }
            }
        }
        panic!("no transform of {r},{g},{b}")
    }

    /// An `emjc` image of straight RGBA pixels, each row predicted with `filters[row % len]`. Residuals beyond
    /// +-127 get appendix entries.
    pub(crate) fn encode(width: usize, height: usize, rgba: &[u8], filters: &[u8]) -> Vec<u8> {
        let pixels = width * height;
        let values: Vec<i32> = (0..pixels).flat_map(|i| forward(i32::from(rgba[i * 4]), i32::from(rgba[i * 4 + 1]), i32::from(rgba[i * 4 + 2]))).collect();
        let mut alpha: Vec<u8> = (0..pixels).map(|i| rgba[i * 4 + 3]).collect();
        let rows: Vec<u8> = (0..height).map(|y| filters[y % filters.len()]).collect();
        let mut residuals = Vec::with_capacity(pixels * 3);
        let mut offsets: Vec<(usize, u8)> = Vec::new();
        for y in 0..height {
            for x in 0..width {
                let i = y * width + x;
                let left = |c: usize| values[(i - 1) * 3 + c];
                let upper = |c: usize| values[(i - width) * 3 + c];
                let prediction: [i32; 3] = match rows[y] {
                    1 if x > 0 && y > 0 => {
                        let corner = values[(i - width - 1) * 3];
                        if (left(0) - corner).abs() < (upper(0) - corner).abs() {
                            [upper(0), upper(1), upper(2)]
                        } else {
                            [left(0), left(1), left(2)]
                        }
                    }
                    4 if x > 0 && y > 0 => [0, 1, 2].map(|c| average(left(c), upper(c))),
                    1 | 2 | 4 if x > 0 => [left(0), left(1), left(2)],
                    1 | 3 | 4 if y > 0 => [upper(0), upper(1), upper(2)],
                    _ => [0; 3],
                };
                for c in 0..3 {
                    let diff = values[i * 3 + c] - prediction[c];
                    let m = ((diff.abs() - 127).max(0) + 127) / 128;
                    assert!(m <= 3, "residual {diff} out of range");
                    let offset = 128 * m;
                    if m > 0 {
                        offsets.push((i * 3 + c, m as u8));
                    }
                    residuals.push(if diff >= 0 { 2 * (diff - offset) } else { 2 * (-diff - offset) + 1 } as u8);
                }
            }
        }
        let mut appendix = Vec::new();
        let mut at = 0;
        for (position, m) in offsets {
            let mut gap = position - at;
            while gap > 63 {
                appendix.push(63 << 2);
                gap -= 64;
            }
            appendix.push(((gap as u8) << 2) | m);
            at = position + 1;
        }
        let mut planes = Vec::new();
        planes.append(&mut alpha);
        planes.extend(&rows);
        planes.extend(&residuals);
        planes.extend(&appendix);
        let mut out = b"emj1".to_vec();
        for v in [0u16, 0xa101, width as u16, height as u16, appendix.len() as u16, 0] {
            out.extend(v.to_le_bytes());
        }
        lzfse_rust::encode_bytes(&planes, &mut out).unwrap();
        out
    }

    fn sample(width: usize, height: usize) -> Vec<u8> {
        let mut rgba = Vec::new();
        for y in 0..height {
            for x in 0..width {
                // Hard edges (large residuals), gradients and an opaque picture.
                let (r, g, b) = if (x / 3 + y / 2) % 2 == 0 { (255, 10, 0) } else { ((x * 37 % 256) as u8, (y * 53 % 256) as u8, ((x * y) % 256) as u8) };
                rgba.extend([r, g, b, 255]);
            }
        }
        rgba
    }

    #[test]
    fn every_filter_and_the_appendix_decode_to_the_encoded_pixels() {
        for filters in [&[0u8][..], &[1], &[2], &[3], &[4], &[0, 1, 2, 3, 4]] {
            let (w, h) = (23, 17);
            let rgba = sample(w, h);
            let data = encode(w, h, &rgba, filters);
            // Hard edges need appendix entries.
            assert!(u16::from_le_bytes([data[12], data[13]]) > 0, "filters {filters:?}");
            assert_eq!(decode(&data), Some((w as u32, h as u32, rgba.clone())), "filters {filters:?}");
            let png = png(&data).unwrap();
            assert_eq!(image::load_from_memory(&png).unwrap().to_rgba8().into_raw(), rgba);
        }
        // Every colour channel value survives the transform.
        for r in (0..256).step_by(5) {
            for g in (0..256).step_by(7) {
                for b in (0..256).step_by(3) {
                    let [base, p, q] = forward(r, g, b);
                    assert_eq!(inverse(base, p, q), [r as u8, g as u8, b as u8]);
                }
            }
        }
    }

    #[test]
    fn premultiplied_edges_are_divided_by_alpha_and_damaged_data_is_refused() {
        // A red disc whose soft edge is premultiplied: half-transparent red is stored as (128, 0, 0, 128).
        let rgba = [255, 0, 0, 255, 128, 0, 0, 128, 0, 0, 0, 0, 255, 0, 0, 255];
        let (_, _, out) = decode(&encode(2, 2, &rgba, &[2])).unwrap();
        assert_eq!(out, [255, 0, 0, 255, 255, 0, 0, 128, 0, 0, 0, 0, 255, 0, 0, 255]);
        // Straight colours (brighter than their alpha) are kept.
        let straight = [255, 255, 255, 64, 0, 0, 0, 255, 10, 20, 30, 255, 255, 0, 0, 255];
        assert_eq!(decode(&encode(2, 2, &straight, &[0])).unwrap().2, straight);
        let mut data = encode(2, 2, &straight, &[0]);
        assert!(decode(&data[..20]).is_none());
        data[0] = b'x';
        assert!(decode(&data).is_none());
    }
}
