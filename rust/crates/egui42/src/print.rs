//! Printing on Linux (and other non-Windows systems) through CUPS: every print job is handed to `lp`, the CUPS
//! command every desktop distribution installs with its printing system, as a PDF. Jobs that are PDFs print as
//! they are (DOC42's documents laid out by doc42-core exactly as the Pages view and Save As PDF, LBL42's label
//! sheets, PDF42's document); pages of scenes (XLS42's sheets, PPT42's slides, IMG42's pictures, SCN42's scans)
//! are drawn into a PDF first by `suite42_app::print_pdf`, at the job's paper size and margins. Printers come
//! from `lpstat`. RichEdit jobs exist only on Windows (DOC42 prints its PDF here).
use std::path::Path;
use std::sync::Arc;

/// A PDF waiting for the print dialog.
pub(crate) struct PdfPrint {
    pub(crate) pdf: Arc<[u8]>,
    /// Shrink pages to the paper instead of printing at actual size.
    pub(crate) fit: bool,
    pub(crate) pages: usize,
    pub(crate) printers: Vec<String>,
    pub(crate) printer: usize,
    pub(crate) copies: u32,
    /// `None` prints every page; otherwise first and last page, from 1.
    pub(crate) range: Option<(usize, usize)>,
    pub(crate) error: Option<String>,
}

impl PdfPrint {
    pub(crate) fn new(pdf: Arc<[u8]>, fit: bool, spooler: &Spooler) -> Result<Self, String> {
        let pages = page_count(&pdf)?;
        let (printers, default) = (spooler.printers)();
        let printer = default.and_then(|d| printers.iter().position(|p| *p == d)).unwrap_or(0);
        Ok(Self { pdf, fit, pages, printers, printer, copies: 1, range: None, error: None })
    }

    /// The `lp` arguments for this job and the spooled file.
    pub(crate) fn arguments(&self, title: &str, file: &Path) -> Result<Vec<String>, String> {
        lp_arguments(self.printers.get(self.printer).map(String::as_str), self.copies, self.range, self.pages, self.fit, title, file)
    }
}

/// How printers are listed and jobs are submitted; tests replace both so nothing reaches a real printer.
#[derive(Clone, Copy)]
pub struct Spooler {
    /// Printer names and the default printer.
    pub printers: fn() -> (Vec<String>, Option<String>),
    /// Run `lp` with these arguments; the job's message on success.
    pub submit: fn(&[String]) -> Result<String, String>,
}

impl Default for Spooler {
    fn default() -> Self {
        Self { printers: cups_printers, submit: cups_submit }
    }
}

/// Number of pages of the PDF, for the dialog's page range.
pub(crate) fn page_count(pdf: &[u8]) -> Result<usize, String> {
    let count = lopdf::Document::load_mem(pdf).map_err(|e| e.to_string())?.get_pages().len();
    if count == 0 {
        return Err("The document has no pages to print".into());
    }
    Ok(count)
}

/// `lp` options: title, copies, printer, page range and scaling, then the file.
pub(crate) fn lp_arguments(
    printer: Option<&str>,
    copies: u32,
    range: Option<(usize, usize)>,
    pages: usize,
    fit: bool,
    title: &str,
    file: &Path,
) -> Result<Vec<String>, String> {
    if !(1..=999).contains(&copies) {
        return Err("Copies must be between 1 and 999".into());
    }
    let mut args = vec!["-t".to_owned(), title.to_owned(), "-n".to_owned(), copies.to_string()];
    if let Some(printer) = printer {
        args.push("-d".into());
        args.push(printer.into());
    }
    if let Some((first, last)) = range {
        if first == 0 || last < first || last > pages {
            return Err(format!("Choose pages between 1 and {pages}"));
        }
        if (first, last) != (1, pages) {
            args.push("-P".into());
            args.push(if first == last { first.to_string() } else { format!("{first}-{last}") });
        }
    }
    args.push("-o".into());
    args.push(if fit { "fit-to-page" } else { "print-scaling=none" }.into());
    args.push("--".into());
    args.push(file.to_string_lossy().into_owned());
    Ok(args)
}

/// Printer names from `lpstat -e` and the default from `lpstat -d` ("system default destination: NAME").
fn cups_printers() -> (Vec<String>, Option<String>) {
    let run = |arg: &str| {
        std::process::Command::new("lpstat")
            .arg(arg)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default()
    };
    parse_printers(&run("-e"), &run("-d"))
}

pub(crate) fn parse_printers(list: &str, default: &str) -> (Vec<String>, Option<String>) {
    let printers: Vec<String> = list.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned).collect();
    let default = default
        .lines()
        .find_map(|l| l.split_once(':').filter(|(k, _)| k.contains("default destination")).map(|(_, v)| v.trim().to_owned()))
        .filter(|d| !d.is_empty());
    (printers, default)
}

fn cups_submit(args: &[String]) -> Result<String, String> {
    let output = std::process::Command::new("lp").args(args).output().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            "No printing system was found. Install CUPS (the cups-client package) to print.".to_owned()
        } else {
            e.to_string()
        }
    })?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    } else {
        let error = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        Err(if error.is_empty() { "The print job was not accepted".into() } else { error })
    }
}

/// Spool the PDF to a private temporary file, hand it to `lp` (which copies it before returning) and remove it.
pub(crate) fn submit(job: &PdfPrint, title: &str, spooler: &Spooler) -> Result<String, String> {
    let dir = std::env::temp_dir().join(format!("off42-print-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let file = dir.join(format!("{stamp}.pdf"));
    std::fs::write(&file, &job.pdf).map_err(|e| e.to_string())?;
    let result = job.arguments(title, &file).and_then(|args| (spooler.submit)(&args));
    let _ = std::fs::remove_file(&file);
    let _ = std::fs::remove_dir(&dir);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lp_arguments_carry_printer_copies_range_and_scaling() {
        let file = Path::new("/tmp/job.pdf");
        assert_eq!(
            lp_arguments(Some("Office"), 2, Some((2, 3)), 5, false, "Report", file).unwrap(),
            ["-t", "Report", "-n", "2", "-d", "Office", "-P", "2-3", "-o", "print-scaling=none", "--", "/tmp/job.pdf"]
        );
        // The whole document needs no range; no printer means the system default.
        assert_eq!(
            lp_arguments(None, 1, Some((1, 5)), 5, true, "Report", file).unwrap(),
            ["-t", "Report", "-n", "1", "-o", "fit-to-page", "--", "/tmp/job.pdf"]
        );
        assert_eq!(lp_arguments(None, 1, Some((4, 4)), 5, true, "R", file).unwrap()[4..6], ["-P", "4"]);
        assert!(lp_arguments(None, 1, Some((0, 2)), 5, true, "R", file).is_err());
        assert!(lp_arguments(None, 1, Some((3, 6)), 5, true, "R", file).is_err());
        assert!(lp_arguments(None, 0, None, 5, true, "R", file).is_err());
    }

    #[test]
    fn lpstat_output_lists_printers_and_the_default() {
        let (printers, default) = parse_printers("Office_Laser\nPDF\n\n", "system default destination: PDF\n");
        assert_eq!(printers, ["Office_Laser", "PDF"]);
        assert_eq!(default.as_deref(), Some("PDF"));
        assert_eq!(parse_printers("", "no system default destination\n"), (vec![], None));
    }
}
