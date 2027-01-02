//! User preferences, stored as JSON. Unknown or missing fields never stop the app from starting.
use std::{fs, io, path::Path};

use serde::{Deserialize, Serialize};

use crate::shortcut::Shortcut;

/// As many languages as there are keys to switch to them.
pub const MOST_LANGUAGES: usize = 3;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The one in use.
    pub language: String,
    /// The preferred ones, in the order of their keys. Never empty once loaded.
    pub languages: Vec<String>,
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
            languages: Vec::new(),
            microphone: None,
            shortcut: Shortcut::default(),
            sounds: true,
            live_words: true,
        }
    }
}

impl Settings {
    pub fn load(path: &Path) -> Settings {
        let mut settings: Settings =
            fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        settings.languages.truncate(MOST_LANGUAGES);
        if settings.languages.is_empty() {
            settings.languages.push(settings.language.clone());
        }
        settings
    }

    /// Makes `language` a preferred one: beside the others if `add`, or else in place of `current`.
    pub fn prefer(&mut self, language: &str, current: &str, add: bool) {
        let all = &mut self.languages;
        if all.iter().any(|l| l == language) {
            return;
        }
        let place = all.iter().position(|l| l == current);
        match place {
            Some(at) if !add || all.len() >= MOST_LANGUAGES => all[at] = language.into(),
            _ => {
                all.truncate(MOST_LANGUAGES - 1);
                all.push(language.into());
            }
        }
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
    fn preferred_languages() {
        let mut s = Settings::load(Path::new("no such file"));
        assert_eq!(s.languages, ["en"]);
        s.prefer("fr", "en", false);
        assert_eq!(s.languages, ["fr"], "replaces the one in use");
        s.prefer("en", "fr", true);
        s.prefer("fr", "en", false);
        assert_eq!(s.languages, ["fr", "en"], "already there");
        s.prefer("de", "en", true);
        s.prefer("ru", "en", true);
        assert_eq!(s.languages, ["fr", "ru", "de"], "no more than three");
        s.prefer("uk", "xx", false);
        assert_eq!(s.languages, ["fr", "ru", "uk"]);
    }

    #[test]
    fn missing_fields_use_defaults() {
        let s: Settings = serde_json::from_str(r#"{"language":"ru","future":1}"#).unwrap();
        assert_eq!(s, Settings { language: "ru".into(), ..Settings::default() });
    }
}
