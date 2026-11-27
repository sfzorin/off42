#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
pub mod pdfium;
#[cfg(windows)]
mod winrt;
#[cfg(windows)]
pub use winrt::*;
