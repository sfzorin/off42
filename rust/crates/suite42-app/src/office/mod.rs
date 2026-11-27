//! In-memory file operations shared by the CLI and the web and mobile bindings.
mod document;
mod fields;
mod labels;
mod pdf;
mod presentation;
mod raster;
mod spreadsheet;
mod stamps;

pub use document::*;
pub use fields::*;
pub use labels::*;
pub use pdf::*;
pub use presentation::*;
pub use raster::*;
pub use spreadsheet::*;
pub use stamps::*;

pub type Result<T> = std::result::Result<T, String>;
fn json_string(value: &serde_json::Value) -> String {
    value.to_string()
}
