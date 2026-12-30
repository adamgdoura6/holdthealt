//! User preferences, stored as JSON. Unknown or missing fields never stop the app from starting.
use std::{fs, io, path::Path};

use serde::{Deserialize, Serialize};

use crate::shortcut::Shortcut;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub language: String,
    /// The Windows id of the chosen microphone; `None` follows the system default.
    pub microphone: Option<String>,
    pub shortcut: Shortcut,
    pub sounds: bool,
    pub live_words: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            language: "en".into(),
            microphone: None,
            shortcut: Shortcut::default(),
            sounds: true,
            live_words: true,
        }
    }
}

impl Settings {
    pub fn load(path: &Path) -> Settings {
        fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    /// Writes beside the file and renames, so a crash cannot leave half a file.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let temporary = path.with_extension("tmp");
        fs::write(&temporary, serde_json::to_vec_pretty(self)?)?;
        fs::rename(temporary, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_fields_use_defaults() {
        let s: Settings = serde_json::from_str(r#"{"language":"ru","future":1}"#).unwrap();
        assert_eq!(s, Settings { language: "ru".into(), ..Settings::default() });
    }
}
