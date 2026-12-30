//! Writes the capsule's states over a white and a dark strip, as a PPM picture.
//! `cargo run -p holdthealt-core --example capsule -- out.ppm`
use holdthealt_core::capsule::{Capsule, Frame, Mode};

fn main() {
    let scaling = 3.0;
    let mut shots = Vec::new();
    let mut shot = |capsule: &Capsule| {
        let mut frame = Frame::new(scaling);
        frame.draw(capsule, scaling);
        shots.push(frame);
    };
    let run = |capsule: &mut Capsule, seconds: f32, level: f32| {
        for _ in 0..(seconds * 100.0) as usize {
            capsule.advance(0.01, level);
        }
    };
    let mut capsule = Capsule::new(false);
    capsule.set_mode(Mode::Listening);
    for (seconds, level) in [(0.1, 0.0), (0.6, 0.9), (0.3, 0.45), (0.6, 0.0)] {
        run(&mut capsule, seconds, level);
        shot(&capsule);
    }
    capsule.set_mode(Mode::Transcribing);
    run(&mut capsule, 0.7, 0.0);
    shot(&capsule);
    capsule.set_mode(Mode::Hidden);
    run(&mut capsule, 0.15, 0.0);
    shot(&capsule);

    let (w, h) = (shots[0].width, shots[0].height);
    let mut out = format!("P6 {} {} 255\n", w * 2, h * shots.len()).into_bytes();
    for frame in &shots {
        for row in 0..h {
            for background in [250.0, 32.0] {
                for p in frame.pixels[row * w * 4..(row + 1) * w * 4].chunks(4) {
                    let value = p[0] as f32 + background * (1.0 - p[3] as f32 / 255.0);
                    out.extend_from_slice(&[value as u8; 3]);
                }
            }
        }
    }
    std::fs::write(std::env::args().nth(1).expect("output path"), out).unwrap();
}
