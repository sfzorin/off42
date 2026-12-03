// Build script shared by the GUI apps (`build = "../../scripts/windows-icon-build.rs"`): on Windows targets it links
// the app's icon resource (<package>-icon.res from rc.exe or <package>-icon.o from windres) that the packaging
// scripts compile from rust/resources/app-icons/<package>.ico into OFF42_WINDOWS_RES_DIR. Without that variable
// (development builds, other platforms) it does nothing.
fn main() {
    println!("cargo:rerun-if-env-changed=OFF42_WINDOWS_RES_DIR");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let Ok(dir) = std::env::var("OFF42_WINDOWS_RES_DIR") else { return };
    let app = std::env::var("CARGO_PKG_NAME").expect("cargo sets CARGO_PKG_NAME");
    for ext in ["res", "o"] {
        let path = std::path::Path::new(&dir).join(format!("{app}-icon.{ext}"));
        if path.exists() {
            println!("cargo:rerun-if-changed={}", path.display());
            println!("cargo:rustc-link-arg-bins={}", path.display());
            return;
        }
    }
    panic!("OFF42_WINDOWS_RES_DIR has no {app}-icon.res or {app}-icon.o");
}
