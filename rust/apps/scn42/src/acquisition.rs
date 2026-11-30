//! Source selection is shared by the desktop hosts. Drivers receive the original device ID
//! and source value, even when the display names are translated or identical.
use serde::{Deserialize, Serialize};
use std::sync::{atomic::AtomicBool, mpsc, Arc};
use suite42_app::localization::text;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Input {
    pub device_id: String,
    pub device_name: String,
    pub source: String,
}

impl Input {
    fn label(&self) -> String {
        let source = match self.source.as_str() {
            "" => text("Default"),
            "Both sides (duplex)" => format!(
                "{} · {}",
                text("Document Feeder"),
                text("Both sides (duplex)")
            ),
            source => text(source),
        };
        format!("{} — {}", self.device_name, source)
    }
}

#[derive(Default)]
pub struct Scanner {
    pub selected: Option<Input>,
    options: Vec<Input>,
    discovery: Option<mpsc::Receiver<Result<Vec<Input>, String>>>,
    pub show_picker: bool,
    pub cancel: Option<Arc<AtomicBool>>,
}

impl Scanner {
    pub fn load() -> Self {
        let mut scanner = Self::default();
        scanner.selected = settings_path()
            .and_then(|path| {
                use std::io::Read;
                let file = std::fs::File::open(path).ok()?;
                serde_json::from_reader(file.take(65536)).ok()
            })
            .flatten();
        scanner
    }

    pub fn selected_label(&self) -> String {
        self.selected.as_ref().map(Input::label).unwrap_or_else(|| {
            text(if cfg!(windows) {
                "Default"
            } else {
                "Choose…"
            })
        })
    }

    pub fn discovering(&self) -> bool {
        self.discovery.is_some()
    }

    pub fn discover(&mut self) {
        self.options.clear();
        self.show_picker = false;
        let (tx, rx) = mpsc::channel();
        self.discovery = Some(rx);
        std::thread::spawn(move || {
            #[cfg(windows)]
            let result = super::wia::inputs();
            #[cfg(not(windows))]
            let result = super::sane::inputs();
            let _ = tx.send(result);
        });
    }

    pub fn poll(&mut self) -> Option<Result<(), String>> {
        let result = match self.discovery.as_ref()?.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => Err("Scanner discovery stopped".into()),
        };
        self.discovery = None;
        self.show_picker = cfg!(windows); // The native WIA dialog can also find legacy devices.
        Some(result.and_then(|options| {
            if options.is_empty() && !cfg!(windows) {
                return Err(text("No scanner found"));
            }
            self.options = options;
            self.show_picker = true;
            Ok(())
        }))
    }

    pub fn choices(&self) -> Vec<String> {
        let mut labels: Vec<String> = self.options.iter().map(Input::label).collect();
        let names = labels.clone();
        for (index, label) in labels.iter_mut().enumerate() {
            if names.iter().filter(|other| *other == &names[index]).count() > 1 {
                *label = format!("{} ({})", label, self.options[index].device_id);
            }
        }
        if cfg!(windows) {
            labels.insert(0, text("Default"));
        }
        labels
    }

    pub fn current_choice(&self) -> String {
        let choices = self.choices();
        let index = self
            .selected
            .as_ref()
            .and_then(|selected| {
                self.options.iter().position(|input| {
                    input.device_id == selected.device_id && input.source == selected.source
                })
            })
            .map(|i| i + usize::from(cfg!(windows)))
            .unwrap_or(0);
        choices.get(index).cloned().unwrap_or_default()
    }

    fn choice(&self, label: &str) -> Result<Option<Input>, String> {
        let index = self
            .choices()
            .iter()
            .position(|option| option == label)
            .ok_or_else(|| text("The scanner is not available"))?;
        if cfg!(windows) && index == 0 {
            return Ok(None);
        }
        Ok(Some(
            self.options[index - usize::from(cfg!(windows))].clone(),
        ))
    }

    pub fn choose(&mut self, label: &str) -> Result<(), String> {
        let selected = self.choice(label)?;
        if let Some(path) = settings_path() {
            let dir = path.parent().unwrap();
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
            serde_json::to_writer(file.as_file_mut(), &selected).map_err(|e| e.to_string())?;
            file.persist(path).map_err(|e| e.to_string())?;
        }
        self.selected = selected;
        Ok(())
    }

    pub fn start(
        &mut self,
        generation: u64,
        _window: usize,
        bytes: usize,
        pages: usize,
    ) -> Result<mpsc::Receiver<super::wia::ResultMessage>, String> {
        let cancel = Arc::new(AtomicBool::new(false));
        #[cfg(windows)]
        let receiver = super::wia::start(
            generation,
            _window,
            bytes,
            pages,
            self.selected.clone(),
            cancel.clone(),
        );
        #[cfg(not(windows))]
        let receiver = {
            let input = self
                .selected
                .clone()
                .ok_or_else(|| text("No scanner found"))?;
            super::sane::start(generation, bytes, pages, input, cancel.clone())
        };
        if self.selected.is_some() {
            self.cancel = Some(cancel);
        }
        Ok(receiver)
    }
}

impl Drop for Scanner {
    fn drop(&mut self) {
        if let Some(cancel) = &self.cancel {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

fn settings_path() -> Option<std::path::PathBuf> {
    Some(
        suite42_app::storage::local_data()?
            .join("SCN42")
            .join("scanner.json"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn duplicate_names_select_the_original_device_id_and_source() {
        let mut scanner = Scanner::default();
        for id in ["first", "second"] {
            scanner.options.push(Input {
                device_id: id.into(),
                device_name: "Office".into(),
                source: "ADF Duplex".into(),
            });
        }
        let choices = scanner.choices();
        let second = choices.last().unwrap();
        let chosen = scanner.choice(second).unwrap().unwrap();
        assert_eq!(chosen.device_id, "second");
        assert_eq!(chosen.source, "ADF Duplex");
        scanner.selected = Some(chosen);
        assert_eq!(scanner.current_choice(), *second);
        assert!(scanner.choice("Disconnected device").is_err());
    }
}
