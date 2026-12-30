//! Downloading language packs, one thread each, while dictation goes on.
use std::{
    fs, io,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
};

use holdthealt_core::languages::{HOST, Language, Pack};
use holdthealt_windows::download;

use crate::{
    files,
    worker::{Outbox, Reply},
};

struct Download {
    pack: &'static Pack,
    bytes: Arc<AtomicUsize>,
}

pub struct Downloads {
    outbox: Outbox,
    running: Vec<Download>,
    /// What to switch to when its pack arrives.
    wanted: Option<Language>,
}

impl Downloads {
    pub fn new(outbox: Outbox) -> Downloads {
        Downloads { outbox, running: Vec::new(), wanted: None }
    }

    /// Whether this started a new download.
    pub fn want(&mut self, language: Language) -> bool {
        self.wanted = Some(language);
        let pack = language.pack;
        if self.running.iter().any(|d| d.pack.name == pack.name) {
            return false;
        }
        let bytes = Arc::new(AtomicUsize::new(0));
        self.running.push(Download { pack, bytes: bytes.clone() });
        let outbox = self.outbox.clone();
        thread::spawn(move || {
            let result = fetch(pack, &bytes);
            outbox.send(Reply::Downloaded { pack: pack.name, result });
        });
        true
    }

    /// The user chose another language in the meantime.
    pub fn want_nothing(&mut self) {
        self.wanted = None;
    }

    /// The language that was waiting for this pack.
    pub fn finished(&mut self, pack: &str) -> Option<Language> {
        self.running.retain(|d| d.pack.name != pack);
        self.wanted.take_if(|l| l.pack.name == pack)
    }

    pub fn wanted(&self) -> Option<Language> {
        self.wanted
    }

    /// The awaited language and how much of it has arrived, in percent.
    pub fn progress(&self) -> Option<(&'static str, usize)> {
        let language = self.wanted?;
        let download = self.running.iter().find(|d| d.pack.name == language.pack.name)?;
        Some((language.name, download.bytes.load(Ordering::Relaxed) * 100 / language.pack.size))
    }
}

fn fetch(pack: &Pack, bytes: &AtomicUsize) -> Result<(), String> {
    let data = download::get(HOST, &pack.path(), pack.size, |n| bytes.store(n, Ordering::Relaxed))?;
    save(&files::downloaded_model(&pack.file()), &pack.unpack(&data)?).map_err(|e| e.to_string())
}

/// Writes beside the file and renames, so a crash cannot leave half a model.
fn save(path: &Path, model: &[u8]) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, model)?;
    fs::rename(temporary, path)
}
