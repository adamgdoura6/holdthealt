//! Real speech through the real model. Get the model first: `uv run scripts/fetch_models.py`.
use std::{path::Path, time::Instant};

use holdthealt_core::{
    engine::{Context, DEFAULT_BEAM, Engine, SAMPLE_RATE},
    live::Live,
    text::edit::Edit,
};

fn root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

fn samples() -> Vec<f32> {
    let wav = std::fs::read(root().join("crates/core/tests/audio/jfk.wav")).unwrap();
    let at = wav.windows(4).position(|w| w == b"data").unwrap() + 8;
    wav[at..].as_chunks().0.iter().map(|&b| i16::from_le_bytes(b) as f32 / 32768.0).collect()
}

#[test]
fn recognizes_speech() {
    let models = root().join("models");
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(4);
    let start = Instant::now();
    let engine =
        Engine::load(&models.join("en-ru-uk.tzf"), &models.join("silero_vad.onnx"), threads, DEFAULT_BEAM).unwrap();
    println!("loaded in {:?}, languages {:?}", start.elapsed(), engine.languages());
    let audio = samples();
    for beam in [4, 16] {
        let engine =
            Engine::load(&models.join("en-ru-uk.tzf"), &models.join("silero_vad.onnx"), threads, beam).unwrap();
        for seconds in [3, 11] {
            let part = &audio[..(seconds * SAMPLE_RATE).min(audio.len())];
            let start = Instant::now();
            let text = engine.transcribe(part, "en", &Context::default(), &[]).unwrap();
            println!("beam {beam}, {seconds} s of speech, {threads} threads: {:?}: {text}", start.elapsed());
        }
    }
    let text = engine.transcribe(&audio, "en", &Context::default(), &["Kennedy".into()]).unwrap().to_lowercase();
    assert!(text.contains("ask not what your country can do for you"), "{text}");
    assert!(!text.contains('\n'));
    let silence = engine.transcribe(&vec![0.0; SAMPLE_RATE], "en", &Context::default(), &[]).unwrap();
    assert_eq!(silence, "");
}

#[test]
fn live_words_rarely_change_once_typed() {
    let models = root().join("models");
    let engine = Engine::load(&models.join("en-ru-uk.tzf"), &models.join("silero_vad.onnx"), 2, DEFAULT_BEAM).unwrap();
    let mut live = Live::new(&engine, "en", &Context::default(), &[]).unwrap();
    let (mut typed, mut erased, mut busy) = (String::new(), 0, 0.0);
    for (i, chunk) in samples().chunks(SAMPLE_RATE / 10).enumerate() {
        let start = Instant::now();
        let text = live.push(chunk);
        busy += start.elapsed().as_secs_f32();
        if let Some(text) = text {
            let edit = Edit::between(&typed, &text.steady);
            erased += edit.erase;
            typed = text.steady;
            println!("{:4.1} s, delete {}: {typed}", i as f32 / 10.0, edit.erase);
        }
    }
    println!("live words were busy for {busy:.2} s of 11 s");
    assert!(typed.to_lowercase().contains("ask not what your country can do for you"), "{typed}");
    // One or two words. It varies a little, since tinyasr looks again less often on a busy machine.
    assert!(erased <= 20, "{erased} characters were retyped");
}
