use image::{ImageDecoder, ImageFormat, ImageReader, Limits};
use std::{ffi::c_void, io::Cursor, path::Path};
use suite42_app::platform::OcrImage;
use suite42_core::ocr::Word;

type Receive = extern "C" fn(*mut c_void, *const u8, usize);
type ReceiveWord = extern "C" fn(*mut c_void, *const u8, usize, u32, u32, u32, u32);

extern "C" {
    fn off42_vision_recognize(
        data: *const u8,
        size: usize,
        receive: Receive,
        output: *mut c_void,
    ) -> bool;
    fn off42_vision_pixels(
        rgba: *const u8,
        width: u32,
        height: u32,
        word: ReceiveWord,
        words: *mut c_void,
        failure: Receive,
        error: *mut c_void,
    ) -> bool;
}

extern "C" fn receive(output: *mut c_void, bytes: *const u8, length: usize) {
    if length > 0 {
        // The shim calls back synchronously while its UTF-8 NSData and our output are alive.
        unsafe {
            (*output.cast::<Vec<u8>>()).extend_from_slice(std::slice::from_raw_parts(bytes, length))
        };
    }
}

pub(crate) fn recognize(input: &Path) -> Result<String, String> {
    let data = super::read_input(input, img42_core::MAX_FILE_BYTES)?;
    validate(&data).map_err(|e| format!("{}: {e}", input.display()))?;
    let mut output = Vec::new();
    let ok = unsafe {
        off42_vision_recognize(
            data.as_ptr(),
            data.len(),
            receive,
            (&mut output as *mut Vec<u8>).cast(),
        )
    };
    let text = String::from_utf8(output).map_err(|_| "Invalid UTF-8 returned by Apple Vision")?;
    if ok {
        Ok(text)
    } else {
        Err(format!("{}: {text}", input.display()))
    }
}

// ImageIO deliberately recovers partial images; OCR must distinguish a bad file from a blank page.
fn validate(bytes: &[u8]) -> Result<(), String> {
    fn dimensions(w: u32, h: u32) -> Result<(), String> {
        if w == 0
            || h == 0
            || w.max(h) > img42_core::MAX_DIMENSION
            || u64::from(w) * u64::from(h) > 64_000_000
        {
            return Err("Invalid image dimensions or image exceeds 64 megapixels".into());
        }
        Ok(())
    }
    let format =
        image::guess_format(bytes).map_err(|_| "Expected a PNG, JPEG, TIFF or BMP image")?;
    match format {
        ImageFormat::Png => {
            let mut options = png::DecodeOptions::default();
            options.set_ignore_checksums(false);
            options.set_skip_ancillary_crc_failures(false);
            options.set_ignore_text_chunk(true);
            let mut decoder = png::Decoder::new_with_options(Cursor::new(bytes), options);
            let invalid = |e| format!("Invalid PNG: {e}");
            let header = decoder.read_header_info().map_err(invalid)?;
            dimensions(header.width, header.height)?;
            let mut reader = decoder.read_info().map_err(invalid)?;
            if reader
                .info()
                .animation_control
                .is_some_and(|c| c.num_frames > 1)
            {
                return Err("Multiple image frames are unsupported".into());
            }
            while reader.next_interlaced_row().map_err(invalid)?.is_some() {}
            reader.finish().map_err(invalid)?;
        }
        ImageFormat::Jpeg => {
            use zune_jpeg::zune_core::{
                bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions,
            };
            suite42_app::pdf::images::validate_jpeg_structure(bytes)?;
            let options = DecoderOptions::default()
                .set_strict_mode(true)
                .set_max_width(img42_core::MAX_DIMENSION as usize)
                .set_max_height(img42_core::MAX_DIMENSION as usize);
            let mut decoder =
                zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(bytes), options);
            let invalid = |e| format!("Invalid JPEG: {e}");
            decoder.decode_headers().map_err(invalid)?;
            let info = decoder.info().ok_or("Missing JPEG header")?;
            dimensions(info.width.into(), info.height.into())?;
            if matches!(
                decoder.input_colorspace(),
                Some(ColorSpace::Luma | ColorSpace::YCbCr)
            ) {
                decoder.set_options(options.jpeg_set_out_colorspace(ColorSpace::Luma));
            }
            decoder.decode().map_err(invalid)?;
        }
        ImageFormat::Bmp | ImageFormat::Tiff => {
            let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
            let mut limits = Limits::default();
            limits.max_image_width = Some(img42_core::MAX_DIMENSION);
            limits.max_image_height = Some(img42_core::MAX_DIMENSION);
            limits.max_alloc = Some(256 * 1024 * 1024);
            reader.limits(limits);
            let invalid = |e| format!("Invalid {format:?}: {e}");
            let decoder = reader.into_decoder().map_err(invalid)?;
            let (width, height) = decoder.dimensions();
            dimensions(width, height)?;
            let total = decoder.total_bytes();
            if total > 256 * 1024 * 1024 {
                return Err("Decoded image exceeds 256 MiB".into());
            }
            decoder
                .read_image(&mut vec![0; total as usize])
                .map_err(invalid)?;
        }
        _ => return Err("Expected a PNG, JPEG, TIFF or BMP image".into()),
    }
    Ok(())
}

extern "C" fn receive_word(
    output: *mut c_void,
    bytes: *const u8,
    len: usize,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
) {
    // The shim sends nonempty strings encoded by NSString and integral, clipped pixel rectangles.
    let text = unsafe { std::slice::from_raw_parts(bytes, len) };
    let word = Word {
        text: String::from_utf8_lossy(text).into_owned(),
        x,
        y,
        width,
        height,
    };
    unsafe {
        (*output.cast::<Vec<Word>>()).push(word);
    }
}

pub(crate) fn recognize_pixels(image: &OcrImage<'_>) -> Result<(Vec<Word>, String), String> {
    let count = u64::from(image.width) * u64::from(image.height);
    if count == 0 || count > 4_000_000 || image.pixels.len() as u64 != count * 4 {
        return Err("Invalid RGBA image for PDF recognition".into());
    }
    let mut words = Vec::new();
    let mut error = Vec::new();
    let ok = unsafe {
        off42_vision_pixels(
            image.pixels.as_ptr(),
            image.width,
            image.height,
            receive_word,
            (&mut words as *mut Vec<Word>).cast(),
            receive,
            (&mut error as *mut Vec<u8>).cast(),
        )
    };
    if ok {
        Ok((words, "auto".into()))
    } else {
        Err(String::from_utf8_lossy(&error).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::validate;
    const JPEG: &[u8] = include_bytes!("../../tests/fixtures/images/quadrants.jpg");

    #[test]
    fn accepts_padding_after_the_main_jpeg_end_marker() {
        let mut padded = JPEG.to_vec();
        padded.extend_from_slice(&[0, 0]);
        validate(&padded).unwrap();
    }

    #[test]
    fn rejects_missing_main_eoi_even_with_eoi_inside_an_app_segment() {
        let without_eoi = JPEG.strip_suffix(&[0xff, 0xd9]).unwrap();
        let mut damaged = vec![0xff, 0xd8, 0xff, 0xef, 0, 4, 0xff, 0xd9];
        damaged.extend_from_slice(&without_eoi[2..]);
        assert!(validate(&damaged).is_err());
    }
}
