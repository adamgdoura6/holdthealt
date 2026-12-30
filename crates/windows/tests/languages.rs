//! Downloads a real language pack the way the app does, and loads it.
#![cfg(windows)]
use std::{cell::Cell, fs, path::Path};

use holdthealt_core::{
    engine::Engine,
    languages::{self, HOST},
};
use holdthealt_windows::download;

#[test]
fn downloads_a_language() {
    let french = languages::find("fr").unwrap();
    let seen = Cell::new(0);
    let data = download::get(HOST, &french.pack.path(), french.pack.size, |bytes| seen.set(bytes)).unwrap();
    assert_eq!((data.len(), seen.get()), (french.pack.size, french.pack.size));
    let file = std::env::temp_dir().join(french.pack.file());
    fs::write(&file, french.pack.unpack(&data).unwrap()).unwrap();
    let vad = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../models/silero_vad.onnx"));
    let engine = Engine::load(&file, vad, 1, 4).unwrap();
    assert!(engine.languages().contains(&"fr".to_string()));
    let _ = fs::remove_file(file);
    assert!(download::get(HOST, "/dkaraush/tinyasr/nothing-here", 1000, |_| {}).unwrap_err().contains("404"));
}
