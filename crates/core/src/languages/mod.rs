//! The languages tinyasr knows, and the packs they come in.
use std::io::Read;

use flate2::read::GzDecoder;
use sha2::{Digest, Sha256};

mod packs;
pub use packs::PACKS;

pub const HOST: &str = "raw.githubusercontent.com";
/// The tinyasr version the packs and their checksums belong to.
const COMMIT: &str = "c2e03f26442ab2e4b9e14c3919a85eede2f86d84";
/// Used until the user chooses, and whenever another language cannot be loaded.
pub const DEFAULT: &str = "en";

pub struct Pack {
    pub name: &'static str,
    /// Bytes to download.
    pub size: usize,
    sha256: &'static str,
    /// Codes and English names.
    languages: &'static [(&'static str, &'static str)],
}

#[derive(Clone, Copy)]
pub struct Language {
    pub code: &'static str,
    pub name: &'static str,
    pub pack: &'static Pack,
}

/// Every language, by name.
pub fn all() -> Vec<Language> {
    let mut all: Vec<_> = PACKS
        .iter()
        .flat_map(|pack| pack.languages.iter().map(move |&(code, name)| Language { code, name, pack }))
        .collect();
    all.sort_by_key(|l| l.name);
    all
}

pub fn find(code: &str) -> Option<Language> {
    all().into_iter().find(|l| l.code == code)
}

impl Pack {
    /// The path on [`HOST`].
    pub fn path(&self) -> String {
        format!("/dkaraush/tinyasr/{COMMIT}/models/{}.tzf.gz", self.name)
    }

    pub fn file(&self) -> String {
        format!("{}.tzf", self.name)
    }

    /// Checks a download and unpacks it.
    pub fn unpack(&self, download: &[u8]) -> Result<Vec<u8>, String> {
        let sum: String = Sha256::digest(download).iter().map(|b| format!("{b:02x}")).collect();
        if sum != self.sha256 {
            return Err(format!("{}: {} bytes do not match the checksum", self.name, download.len()));
        }
        let mut model = Vec::new();
        GzDecoder::new(download).read_to_end(&mut model).map_err(|e| format!("{}: {e}", self.name))?;
        Ok(model)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_is_listed_once() {
        let all = all();
        let distinct = |mut values: Vec<&str>| {
            values.sort();
            values.dedup();
            values.len()
        };
        assert_eq!(all.len(), 94);
        assert_eq!(distinct(all.iter().map(|l| l.code).collect()), all.len());
        assert_eq!(distinct(all.iter().map(|l| l.name).collect()), all.len());
        assert_eq!(find(DEFAULT).unwrap().pack.name, "en-ru-uk");
        assert!(find("xx").is_none());
    }

    #[test]
    fn refuses_a_damaged_download() {
        assert!(PACKS[0].unpack(b"not a pack").is_err());
    }
}
