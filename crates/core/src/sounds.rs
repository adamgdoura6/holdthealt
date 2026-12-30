//! Short cues, made here so there are no audio files to ship.
const RATE: u32 = 44_100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    Start,
    Stop,
    Error,
}

/// A mono 16-bit WAV file.
pub fn wav(cue: Cue) -> Vec<u8> {
    let (from, to, seconds) = match cue {
        Cue::Start => (520.0, 780.0, 0.09),
        Cue::Stop => (780.0, 520.0, 0.09),
        Cue::Error => (240.0, 200.0, 0.18),
    };
    let count = (RATE as f32 * seconds) as usize;
    let mut phase = 0.0f32;
    let mut data = Vec::with_capacity(count * 2);
    for i in 0..count {
        let t = i as f32 / count as f32;
        phase += std::f32::consts::TAU * (from + (to - from) * t) / RATE as f32;
        let level = (std::f32::consts::PI * t).sin().powi(2) * 0.14;
        data.extend_from_slice(&((phase.sin() * level * i16::MAX as f32) as i16).to_le_bytes());
    }
    let mut out = Vec::with_capacity(44 + data.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    for v in [1u16, 1] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for v in [RATE, RATE * 2] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for v in [2u16, 16] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&data);
    out
}
