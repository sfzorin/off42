fn main() {
    #[cfg(feature = "apple-store-system-hash")]
    if std::env::var("CARGO_CFG_TARGET_VENDOR").as_deref() == Ok("apple") {
        let source = "src/office/apple_hash.c";
        println!("cargo:rerun-if-changed={source}");
        cc::Build::new().file(source).compile("off42_apple_digest");
    }
}
