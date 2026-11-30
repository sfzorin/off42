//! Linux acquisition using the device and option names advertised by SANE.
use super::{
    acquisition::Input,
    wia::{Pages, ResultMessage},
};
use img42_core::ImageDocument;
use std::{
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Child, Command, ExitStatus, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread,
    time::{Duration, Instant},
};

const DEVICE_FORMAT: &str = "--formatted-device-list=%d\t%v\t%m\t%t%n";
const QUERY_TIMEOUT: Duration = Duration::from_secs(30);
const TEXT_LIMIT: u64 = 1024 * 1024;

fn io_error(error: io::Error) -> String {
    error.to_string()
}

fn scanimage() -> Command {
    let mut command = Command::new("scanimage");
    command.env("LC_ALL", "C").stdin(Stdio::null());
    command
}

// scanimage handles SIGTERM by cancelling the SANE operation and releasing the device.
fn stop(child: &mut Child) {
    unsafe extern "C" {
        fn kill(pid: i32, signal: i32) -> i32;
    }
    // This child has not been reaped, so its process ID still belongs to it.
    unsafe {
        kill(child.id() as i32, 15);
    }
    let deadline = Instant::now() + Duration::from_secs(1);
    while Instant::now() < deadline {
        if matches!(child.try_wait(), Ok(Some(_))) {
            return;
        }
        thread::sleep(Duration::from_millis(25));
    }
    let _ = child.kill();
    let _ = child.wait();
}

struct Output {
    status: ExitStatus,
    stdout: String,
    stderr: String,
}

fn run(
    command: &mut Command,
    cancel: &AtomicBool,
    timeout: Option<Duration>,
    check_files: impl Fn() -> Result<(), String>,
) -> Result<Output, String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("Scan cancelled".into());
    }
    let mut stdout = tempfile::tempfile().map_err(io_error)?;
    let mut stderr = tempfile::tempfile().map_err(io_error)?;
    let mut child = command
        .stdout(stdout.try_clone().map_err(io_error)?)
        .stderr(stderr.try_clone().map_err(io_error)?)
        .spawn()
        .map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => "Install the SANE scanimage utility to use a scanner".into(),
            _ => format!("Could not start scanimage: {error}"),
        })?;
    let started = Instant::now();
    let result: Result<ExitStatus, String> = (|| loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("Scan cancelled".into());
        }
        if timeout.is_some_and(|limit| started.elapsed() >= limit) {
            return Err("The scanner did not respond in time".into());
        }
        check_files()?;
        if stdout.metadata().map_err(io_error)?.len() > TEXT_LIMIT
            || stderr.metadata().map_err(io_error)?.len() > TEXT_LIMIT
        {
            return Err("scanimage produced too much diagnostic output".into());
        }
        if let Some(status) = child.try_wait().map_err(io_error)? {
            return Ok(status);
        }
        thread::sleep(Duration::from_millis(75));
    })();
    let status = result.inspect_err(|_| stop(&mut child))?;

    fn read_text(file: &mut File) -> Result<String, String> {
        file.seek(SeekFrom::Start(0)).map_err(io_error)?;
        let mut bytes = Vec::new();
        file.take(TEXT_LIMIT + 1)
            .read_to_end(&mut bytes)
            .map_err(io_error)?;
        if bytes.len() as u64 > TEXT_LIMIT {
            return Err("scanimage output exceeded its limit".into());
        }
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }
    Ok(Output {
        status,
        stdout: read_text(&mut stdout)?,
        stderr: read_text(&mut stderr)?,
    })
}

fn failure(output: &Output) -> String {
    let detail = output
        .stderr
        .lines()
        .rev()
        .find(|line| !line.is_empty() && !line.starts_with("Batch terminated"))
        .unwrap_or("No diagnostic from the scanner");
    format!("scanimage ({}): {detail}", output.status)
}

fn query(command: &mut Command, cancel: &AtomicBool) -> Result<String, String> {
    let out = run(command, cancel, Some(QUERY_TIMEOUT), || Ok(()))?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(failure(&out))
    }
}

struct Device {
    id: String,
    name: String,
    sheetfed: bool,
}

fn is_feeder(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    ["adf", "feeder", "sheetfed", "sheet-fed", "sheet fed"]
        .iter()
        .any(|part| lower.contains(part))
}

fn scans_multiple_pages(source: &str, sheetfed_device: bool) -> bool {
    if is_feeder(source) {
        return true;
    }
    let lower = source.to_ascii_lowercase();
    sheetfed_device
        && ![
            "flatbed",
            "flat bed",
            "platen",
            "glass",
            "document table",
            "film",
            "transparency",
        ]
        .iter()
        .any(|name| lower.contains(name))
}

fn devices(cancel: &AtomicBool) -> Result<Vec<Device>, String> {
    let listing = query(scanimage().arg(DEVICE_FORMAT), cancel)?;
    let mut found = Vec::new();
    for line in listing.lines() {
        let fields: Vec<_> = line.split('\t').collect();
        let [id, vendor, model, kind] = fields.as_slice() else {
            continue;
        };
        if id.is_empty() || found.iter().any(|d: &Device| d.id == *id) {
            continue;
        }
        let name = format!("{vendor} {model}").trim().to_owned();
        found.push(Device {
            id: (*id).into(),
            name: if name.is_empty() { (*id).into() } else { name },
            sheetfed: is_feeder(kind),
        });
    }
    Ok(found)
}

struct Source {
    name: String,
    settable: bool,
}

fn parse_sources(listing: &str) -> Vec<Source> {
    let default = || {
        vec![Source {
            name: String::new(),
            settable: false,
        }]
    };
    let Some(mut choices) = listing
        .lines()
        .find_map(|line| line.trim_start().strip_prefix("--source "))
    else {
        return default();
    };
    if choices.ends_with(" [inactive]") {
        return default();
    }
    let mut settable = true;
    for flag in [" [advanced]", " [hardware]", " [read-only]"] {
        if let Some(rest) = choices.strip_suffix(flag) {
            choices = rest;
            if flag != " [advanced]" {
                settable = false;
            }
        }
    }
    let (choices, current) = choices
        .rsplit_once(" [")
        .and_then(|(choices, current)| current.strip_suffix(']').map(|c| (choices, c)))
        .unwrap_or((choices, ""));
    if !settable || choices.contains("<string>") || choices.contains("{no_stringlist}") {
        return vec![Source {
            name: current.into(),
            settable: false,
        }];
    }
    let mut sources: Vec<_> = choices
        .split('|')
        .filter(|value| !value.is_empty())
        .map(|name| Source {
            name: name.into(),
            settable: true,
        })
        .collect();
    // Put the driver's current source first when there is no saved preference.
    sources.sort_by_key(|source| source.name != current);
    if sources.is_empty() {
        default()
    } else {
        sources
    }
}

fn sources(device: &Device, cancel: &AtomicBool) -> Result<Vec<Source>, String> {
    let listing = query(
        scanimage()
            .arg(format!("--device-name={}", device.id))
            .args(["--all-options", "--dont-scan"]),
        cancel,
    )?;
    Ok(parse_sources(&listing))
}

pub fn inputs() -> Result<Vec<Input>, String> {
    let cancel = AtomicBool::new(false);
    let mut inputs = Vec::new();
    let mut failures = Vec::new();
    for device in devices(&cancel)? {
        match sources(&device, &cancel) {
            Ok(sources) => inputs.extend(sources.into_iter().map(|source| Input {
                device_id: device.id.clone(),
                device_name: device.name.clone(),
                source: source.name,
            })),
            Err(error) => failures.push(format!("{}: {error}", device.name)),
        }
    }
    if inputs.is_empty() && !failures.is_empty() {
        Err(failures.join("\n"))
    } else {
        Ok(inputs)
    }
}

pub fn start(
    id: u64,
    byte_budget: usize,
    page_budget: usize,
    input: Input,
    cancel: Arc<AtomicBool>,
) -> mpsc::Receiver<ResultMessage> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let result = acquire(input, byte_budget, page_budget, &cancel);
        let result = if cancel.load(Ordering::Relaxed) {
            Ok(Vec::new())
        } else {
            result
        };
        let _ = tx.send((id, result));
    });
    rx
}

fn acquire(
    input: Input,
    byte_budget: usize,
    page_budget: usize,
    cancel: &AtomicBool,
) -> Result<Pages, String> {
    if byte_budget == 0 || page_budget == 0 {
        return Err("Document is at the acquisition limit".into());
    }
    let device = devices(cancel)?
        .into_iter()
        .find(|d| d.id == input.device_id)
        .ok_or("The selected scanner is no longer available")?;
    let source = sources(&device, cancel)?
        .into_iter()
        .find(|s| s.name == input.source)
        .ok_or("The selected scanner source is no longer available")?;
    let feeder = scans_multiple_pages(&source.name, device.sheetfed);
    let count = if feeder { page_budget } else { 1 };
    let dir = tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir()
        .map_err(io_error)?;
    let mut command = scanimage();
    command
        .current_dir(dir.path())
        .arg(format!("--device-name={}", device.id));
    if source.settable {
        command.arg(format!("--source={}", source.name));
    }
    command
        .args(["--format=png", "--batch=page-%d.png"])
        .arg(format!("--batch-count={count}"));
    // Allow room for 16-bit rows and PNG overhead while scanimage writes/renames its .part files.
    let disk_limit = (byte_budget as u64)
        .saturating_mul(2)
        .saturating_add((count as u64) * 1024 * 1024);
    let out = run(&mut command, cancel, None, || {
        let mut bytes = 0u64;
        for entry in fs::read_dir(dir.path()).map_err(io_error)? {
            match entry.map_err(io_error)?.metadata() {
                Ok(meta) => bytes = bytes.saturating_add(meta.len()),
                Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
                Err(err) => return Err(io_error(err)),
            }
        }
        if bytes > disk_limit {
            Err("Acquired images exceed memory limit".into())
        } else {
            Ok(())
        }
    })?;
    read_batch(dir.path(), &out, feeder, count, byte_budget, cancel)
}

fn read_batch(
    dir: &Path,
    out: &Output,
    feeder: bool,
    count: usize,
    byte_budget: usize,
    cancel: &AtomicBool,
) -> Result<Pages, String> {
    // With an explicit batch count scanimage returns SANE_STATUS_NO_DOCS even after a successful batch.
    let empty_feeder = feeder && out.status.code() == Some(7);
    if !out.status.success() && !empty_feeder {
        return Err(failure(out));
    }
    let mut pages = Vec::new();
    let mut remaining = byte_budget;
    for index in 1..=count {
        if cancel.load(Ordering::Relaxed) {
            return Ok(Vec::new());
        }
        let path = dir.join(format!("page-{index}.png"));
        if !path.try_exists().map_err(io_error)? {
            break;
        }
        check_dimensions(&path, remaining)?;
        let page = ImageDocument::open(&path)
            .map_err(|err| format!("Invalid scanned page {index}: {err}"))?;
        remaining = remaining
            .checked_sub(page.pixels().len())
            .ok_or("Acquired images exceed memory limit")?;
        let (x, y) = page.dpi().unwrap_or((150, 150));
        pages.push((page.width(), page.height(), page.pixels().to_vec(), x, y));
    }
    if pages.is_empty() {
        return Err(if empty_feeder {
            "The document feeder is empty"
        } else {
            "The scanner returned no pages"
        }
        .into());
    }
    Ok(pages)
}

fn check_dimensions(path: &Path, remaining: usize) -> Result<(), String> {
    // Validate the PNG's IHDR before asking the image core to allocate its full raster.
    let mut header = [0u8; 24];
    File::open(path)
        .and_then(|mut f| f.read_exact(&mut header))
        .map_err(io_error)?;
    if &header[..16] != b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR" {
        return Err("Invalid scanned PNG".into());
    }
    let w = u32::from_be_bytes(header[16..20].try_into().unwrap());
    let h = u32::from_be_bytes(header[20..24].try_into().unwrap());
    if !(1..=10_000).contains(&w)
        || !(1..=10_000).contains(&h)
        || u64::from(w) * u64::from(h) * 4 > remaining as u64
    {
        return Err("Acquired images exceed page/memory limits".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::ExitStatusExt;

    #[test]
    fn source_names_preserve_the_drivers_arguments_and_current_choice() {
        let choices =
            parse_sources("  --source Flatbed|ADF Front|ADF Duplex [ADF Duplex] [advanced]");
        let names: Vec<_> = choices.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["ADF Duplex", "Flatbed", "ADF Front"]);
        assert!(choices.iter().all(|s| s.settable));
        assert!(is_feeder("Automatic Document Feeder"));
        assert!(!is_feeder("Flatbed"));
        for name in ["Duplex", "Front", ""] {
            assert!(scans_multiple_pages(name, true));
        }
        for name in ["Flatbed", "Platen", "Document Table", "Glass"] {
            assert!(!scans_multiple_pages(name, true));
        }
        let hardware = parse_sources("    --source Glass|Feeder [Feeder] [hardware]");
        assert_eq!(hardware[0].name, "Feeder");
        assert!(!hardware[0].settable);
        for options in ["--mode Gray|Color [Gray]", "--source Glass|ADF [inactive]"] {
            let choices = parse_sources(options);
            assert_eq!(choices.len(), 1);
            assert!(choices[0].name.is_empty() && !choices[0].settable);
        }
    }

    #[test]
    fn end_of_feeder_is_success_only_after_complete_pages() {
        let dir = tempfile::tempdir().unwrap();
        let mut output = Output {
            status: ExitStatus::from_raw(7 << 8),
            stdout: String::new(),
            stderr: String::new(),
        };
        let cancel = AtomicBool::new(false);
        let batch = |out: &Output, budget| read_batch(dir.path(), out, true, 12, budget, &cancel);
        assert!(batch(&output, 48).unwrap_err().contains("empty"));
        for n in 1..=12 {
            let mut page =
                ImageDocument::from_rgba(1, 1, vec![n, n, n, 255], Some((300, 300))).unwrap();
            page.save_as_png(&dir.path().join(format!("page-{n}.png")))
                .unwrap();
        }
        let pages = batch(&output, 48).unwrap();
        assert_eq!(pages.len(), 12);
        assert_eq!(pages[9].2, [10, 10, 10, 255]);
        assert_eq!((pages[0].3, pages[0].4), (300, 300));
        assert!(batch(&output, 47).is_err());
        output.status = ExitStatus::from_raw(6 << 8); // A jam must not silently commit a partial batch.
        assert!(batch(&output, 48).is_err());
    }
}
