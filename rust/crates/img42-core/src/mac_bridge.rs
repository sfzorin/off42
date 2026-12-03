//! C interface for the AppKit image writer. The native editor supplies its composited image
//! and metadata as an in-memory PNG. The same encoder serves the other frontends.
use super::ImageDocument;
use std::ffi::c_void;

type Receive = extern "C" fn(*mut c_void, *const u8, usize);

/// # Safety
/// The caller owns the PNG and optional RGB colour-profile buffers and a valid callback context
/// for the duration of this synchronous call.
#[no_mangle]
pub unsafe extern "C" fn off42_encode_webp(
    png: *const u8,
    length: usize,
    profile: *const u8,
    profile_length: usize,
    context: *mut c_void,
    receive: Option<Receive>,
) -> bool {
    let Some(receive) = receive else { return false };
    if png.is_null() || length == 0 || length as u64 > super::MAX_FILE_BYTES {
        return false;
    }
    let input = unsafe { std::slice::from_raw_parts(png, length) };
    let Ok(mut image) = ImageDocument::open_raster_bytes(input) else { return false };
    // ImageIO can express a standard colour space as a PNG sRGB chunk instead of an
    // embedded profile. WebP carries named colour spaces as ICC data.
    if image.icc.is_none() && profile_length != 0 {
        if profile.is_null() || profile_length > 16 * 1024 * 1024 { return false; }
        let bytes = unsafe { std::slice::from_raw_parts(profile, profile_length) };
        if bytes.get(16..20) != Some(b"RGB ") || bytes.get(36..40) != Some(b"acsp") { return false; }
        image.icc = Some(bytes.to_vec());
    }
    let Ok((bytes, _)) = image.save_snapshot_format("webp") else { return false };
    receive(context, bytes.as_ptr(), bytes.len());
    true
}
