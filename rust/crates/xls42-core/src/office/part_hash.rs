//! SHA-256 of unencrypted Office parts and embedded image bytes.
use crate::Error;

#[cfg(all(target_vendor = "apple", feature = "apple-store-system-hash"))]
mod implementation {
    use super::Error;
    use std::{ffi::c_void, ptr::NonNull};

    extern "C" {
        fn off42_apple_sha256_new() -> *mut c_void;
        fn off42_apple_sha256_update(context: *mut c_void, data: *const u8, length: u32) -> i32;
        fn off42_apple_sha256_final(context: *mut c_void, output: *mut u8) -> i32;
        fn off42_apple_sha256_free(context: *mut c_void);
    }

    pub(crate) struct PartHash(NonNull<c_void>);

    impl PartHash {
        pub(crate) fn new() -> Result<Self, Error> {
            NonNull::new(unsafe { off42_apple_sha256_new() })
                .map(Self)
                .ok_or(Error::Invalid(
                    "Cannot initialize the system SHA-256 digest",
                ))
        }

        pub(crate) fn update(&mut self, data: &[u8]) -> Result<(), Error> {
            for chunk in data.chunks(u32::MAX as usize) {
                // CommonCrypto takes a 32-bit byte count. The C shim owns the context layout.
                if unsafe {
                    off42_apple_sha256_update(self.0.as_ptr(), chunk.as_ptr(), chunk.len() as u32)
                } != 1
                {
                    return Err(Error::Invalid("System SHA-256 update failed"));
                }
            }
            Ok(())
        }

        pub(crate) fn finish(self) -> Result<[u8; 32], Error> {
            let mut out = [0; 32];
            if unsafe { off42_apple_sha256_final(self.0.as_ptr(), out.as_mut_ptr()) } != 1 {
                return Err(Error::Invalid("System SHA-256 finalization failed"));
            }
            Ok(out)
        }
    }

    impl Drop for PartHash {
        fn drop(&mut self) {
            unsafe { off42_apple_sha256_free(self.0.as_ptr()) }
        }
    }
}

#[cfg(not(all(target_vendor = "apple", feature = "apple-store-system-hash")))]
mod implementation {
    use super::Error;
    use sha2::{Digest, Sha256};

    pub(crate) struct PartHash(Sha256);

    impl PartHash {
        pub(crate) fn new() -> Result<Self, Error> {
            Ok(Self(Sha256::new()))
        }

        pub(crate) fn update(&mut self, data: &[u8]) -> Result<(), Error> {
            self.0.update(data);
            Ok(())
        }

        pub(crate) fn finish(self) -> Result<[u8; 32], Error> {
            Ok(self.0.finalize().into())
        }
    }
}

pub(super) use implementation::PartHash;

#[cfg(test)]
mod tests {
    use super::PartHash;

    #[test]
    fn known_digest_after_separate_updates() {
        let mut hash = PartHash::new().unwrap();
        for input in [b"".as_slice(), b"a", b"bc"] {
            hash.update(input).unwrap();
        }
        let hex: String = hash
            .finish()
            .unwrap()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        assert_eq!(
            hex,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
