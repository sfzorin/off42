use std::fs::File;
use std::io::{Cursor, Read, Write};

const PASSWORD: &[u8] = b"qa-known-password";

macro_rules! check_reader {
    ($zip:ident, $path:expr, $disabled:expr) => {{
        let mut archive = $zip::ZipArchive::new(File::open($path).unwrap()).unwrap();
        assert_eq!(archive.len(), 2);
        let mut clear = String::new();
        archive
            .by_name("plain.txt")
            .unwrap()
            .read_to_string(&mut clear)
            .unwrap();
        assert_eq!(clear, "plain fixture");
        assert!(archive.by_name("secret.txt").is_err());
        let mut raw = Vec::new();
        archive
            .by_index_raw(1)
            .unwrap()
            .read_to_end(&mut raw)
            .unwrap();
        assert!(!raw.is_empty());
        assert_ne!(raw, b"encrypted fixture");
        let decoded = archive.by_name_decrypt("secret.txt", PASSWORD);
        if $disabled {
            assert!(matches!(
                decoded,
                Err($zip::result::ZipError::UnsupportedArchive(_))
            ));
        } else {
            let mut value = String::new();
            decoded.unwrap().read_to_string(&mut value).unwrap();
            assert_eq!(value, "encrypted fixture");
        }
    }};
}

macro_rules! check_writer {
    ($zip:ident, $options:expr, $disabled:expr) => {{
        let mut writer = $zip::ZipWriter::new(Cursor::new(Vec::new()));
        writer
            .start_file("first", $zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"first payload").unwrap();
        let start = writer.start_file("secret", $options);
        if $disabled {
            assert!(matches!(
                start,
                Err($zip::result::ZipError::UnsupportedArchive(_))
            ));
        } else {
            start.unwrap();
            writer.write_all(b"encrypted data").unwrap();
        }
        writer
            .start_file("last", $zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"last payload").unwrap();
        let output = writer.finish().unwrap().into_inner();
        let mut reopened = $zip::ZipArchive::new(Cursor::new(output)).unwrap();
        assert_eq!(reopened.len(), if $disabled { 2 } else { 3 });
        for (name, expected) in [("first", "first payload"), ("last", "last payload")] {
            let mut value = String::new();
            reopened
                .by_name(name)
                .unwrap()
                .read_to_string(&mut value)
                .unwrap();
            assert_eq!(value, expected);
        }
        if !$disabled {
            let mut value = String::new();
            reopened
                .by_name_decrypt("secret", PASSWORD)
                .unwrap()
                .read_to_string(&mut value)
                .unwrap();
            assert_eq!(value, "encrypted data");
        }
    }};
}

fn main() {
    let mixed = std::env::args().nth(1).expect("mixed ZIP path");
    let disabled = cfg!(all(target_vendor = "apple", feature = "apple-store"));
    check_reader!(zip6, &mixed, disabled);
    check_reader!(zip9, &mixed, disabled);
    use zip6::unstable::write::FileOptionsExt as _;
    use zip9::unstable::write::FileOptionsExt as _;
    let legacy6 = zip6::write::SimpleFileOptions::default().with_deprecated_encryption(PASSWORD);
    let legacy9 = zip9::write::SimpleFileOptions::default()
        .with_deprecated_encryption(PASSWORD)
        .unwrap();
    check_writer!(zip6, legacy6, disabled);
    check_writer!(zip9, legacy9, disabled);
    println!("ZIP 6.0.0 and 9.4.1 passed: clear entries, raw entries, known-password reading, writing and archive integrity. Apple cleartext-only active: {disabled}.");
}
