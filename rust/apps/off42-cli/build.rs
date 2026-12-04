use std::env;

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    println!("cargo:rerun-if-changed=native/vision.m");
    println!("cargo:rerun-if-changed=native/pdf_render.m");
    println!("cargo:rerun-if-env-changed=MACOSX_DEPLOYMENT_TARGET");
    // cc otherwise selects the installed SDK version as its minimum deployment target.
    let minimum = if env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("aarch64") {
        "11.0"
    } else {
        "10.12"
    };
    cc::Build::new()
        .env(
            "MACOSX_DEPLOYMENT_TARGET",
            env::var("MACOSX_DEPLOYMENT_TARGET")
                .as_deref()
                .unwrap_or(minimum),
        )
        .files(["native/vision.m", "native/pdf_render.m"])
        .flag("-fobjc-arc")
        .compile("off42_vision");
    for framework in [
        "Foundation",
        "CoreFoundation",
        "CoreGraphics",
        "ImageIO",
        "PDFKit",
    ] {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
    // Intel CLI commands unrelated to OCR can still launch on systems predating Vision.
    println!("cargo:rustc-link-arg=-Wl,-weak_framework,Vision");
}
