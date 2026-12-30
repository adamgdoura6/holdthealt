//! Draws the capsule into a bitmap, with smooth edges at any display scaling.
use super::motion::{Capsule, Pose};
use super::{HEIGHT, WIDTH};

const BODY_HEIGHT: f32 = 26.0;
const POINTS: usize = 89;

/// Premultiplied BGRA rows from the top, as `UpdateLayeredWindow` wants them.
pub struct Frame {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

impl Frame {
    pub fn new(scaling: f32) -> Frame {
        let (width, height) = ((WIDTH * scaling).ceil() as usize, (HEIGHT * scaling).ceil() as usize);
        Frame { width, height, pixels: vec![0; width * height * 4] }
    }

    pub fn draw(&mut self, capsule: &Capsule, scaling: f32) {
        self.pixels.fill(0);
        let pose = capsule.pose();
        if !capsule.visible() || pose.scale < 0.01 {
            return;
        }
        let zoom = scaling * pose.scale;
        let body = (BODY_HEIGHT + (82.0 - 34.0 * pose.working) * pose.open) / 2.0;
        let half_line = (44.0 - 17.0 * pose.working) * pose.open;
        let line = Line::new(&pose, half_line);
        for row in 0..self.height {
            for column in 0..self.width {
                let x = (column as f32 + 0.5 - self.width as f32 / 2.0) / zoom;
                let y = (row as f32 + 0.5 - self.height as f32 / 2.0) / zoom;
                // Distance to the capsule's outline, negative inside.
                let outside = (x.abs() - (body - BODY_HEIGHT / 2.0)).max(0.0).hypot(y) - BODY_HEIGHT / 2.0;
                let mut ink = Ink::default();
                ink.over(0.0, coverage(outside, zoom));
                ink.over(1.0, 0.3 * coverage(outside.abs() - 0.5, zoom));
                if outside < 0.0 {
                    ink.over(1.0, pose.line_alpha * coverage(line.distance(x, y) - 0.8, zoom));
                    if let Some(glide) = pose.highlight {
                        let centre = glide * (half_line - 7.0);
                        let glow = (1.0 - (x - centre).abs() / 12.0).max(0.0);
                        let along = (x.abs() - half_line).max(0.0);
                        ink.over(1.0, pose.working * glow * coverage(along.hypot(y) - 1.1, zoom));
                    }
                }
                let at = (row * self.width + column) * 4;
                self.pixels[at..at + 4].copy_from_slice(&ink.bgra());
            }
        }
    }
}

/// Puts white-on-black text, already drawn in `pixels`, into a black bubble with the capsule's edge.
pub fn bubble(pixels: &mut [u8], width: usize, height: usize, scaling: f32) {
    let (half_width, half_height) = (width as f32 / 2.0, height as f32 / 2.0);
    let radius = half_height.min(half_width) - scaling;
    for (i, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let x = (i % width) as f32 + 0.5 - half_width;
        let y = (i / width) as f32 + 0.5 - half_height;
        let outside = (x.abs() - (half_width - scaling - radius)).max(0.0).hypot(y) - radius;
        let mut ink = Ink::default();
        ink.over(pixel[1] as f32 / 255.0, coverage(outside, 1.0));
        ink.over(1.0, 0.3 * coverage(outside.abs() - scaling / 2.0, 1.0));
        *pixel = ink.bgra();
    }
}

/// The app's icon: the voice line on a black disc. Premultiplied BGRA rows from the top.
pub fn icon(size: usize) -> Vec<u8> {
    let zoom = size as f32 / 32.0;
    let wave = |x: f32| (x * 0.55).sin() * 6.5 * (x / 11.0 * std::f32::consts::FRAC_PI_2).cos().max(0.0);
    let mut out = Vec::with_capacity(size * size * 4);
    for row in 0..size {
        for column in 0..size {
            let x = (column as f32 + 0.5) / zoom - 16.0;
            let y = (row as f32 + 0.5) / zoom - 16.0;
            let outside = x.hypot(y) - 15.0;
            let line =
                (-110..=110).map(|k| k as f32 / 10.0).map(|a| (x - a).hypot(y - wave(a))).fold(f32::MAX, f32::min);
            let mut ink = Ink::default();
            ink.over(0.0, coverage(outside, zoom));
            ink.over(1.0, 0.45 * coverage(outside.abs() - 0.6, zoom));
            ink.over(1.0, coverage(line - 1.3, zoom));
            out.extend_from_slice(&ink.bgra());
        }
    }
    out
}

/// How much of a pixel lies inside a shape whose edge is `distance` away.
fn coverage(distance: f32, zoom: f32) -> f32 {
    (0.5 - distance * zoom).clamp(0.0, 1.0)
}

/// Black and white only, so one premultiplied channel is enough.
#[derive(Default)]
struct Ink {
    white: f32,
    alpha: f32,
}

impl Ink {
    fn over(&mut self, white: f32, alpha: f32) {
        self.white = white * alpha + self.white * (1.0 - alpha);
        self.alpha = alpha + self.alpha * (1.0 - alpha);
    }

    fn bgra(&self) -> [u8; 4] {
        let alpha = (self.alpha * 255.0).round() as u8;
        let white = ((self.white * 255.0).round() as u8).min(alpha);
        [white, white, white, alpha]
    }
}

struct Line {
    half: f32,
    heights: [f32; POINTS],
}

impl Line {
    fn new(pose: &Pose, half: f32) -> Line {
        let mut heights = [0.0; POINTS];
        for (k, height) in heights.iter_mut().enumerate() {
            let i = k as f32 - 44.0;
            let taper = (i / 44.0 * std::f32::consts::FRAC_PI_2).cos().powi(2);
            let wave = (i * 0.21 - pose.time * 9.0).sin() * 0.65 + (i * 0.37 + pose.time * 6.0).sin() * 0.35;
            *height = taper * pose.level * 10.0 * pose.open * wave;
        }
        Line { half, heights }
    }

    /// Exact near the line, which is all that shows.
    fn distance(&self, x: f32, y: f32) -> f32 {
        let step = self.half / 44.0;
        if step < 0.01 {
            return x.hypot(y);
        }
        const REACH: f32 = 2.0;
        let index = |x: f32| (x / step + 44.0).clamp(0.0, POINTS as f32 - 2.0) as usize;
        let mut nearest = f32::MAX;
        for k in index(x - REACH)..=index(x + REACH) {
            let (ax, ay) = ((k as f32 - 44.0) * step, self.heights[k]);
            let (dx, dy) = (step, self.heights[k + 1] - ay);
            let t = (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
            nearest = nearest.min((x - ax - t * dx).hypot(y - ay - t * dy));
        }
        nearest
    }
}

#[cfg(test)]
mod tests {
    use super::super::Mode;
    use super::*;

    #[test]
    fn bubble_keeps_the_text_and_clears_the_corners() {
        let mut pixels = vec![0u8; 60 * 30 * 4];
        let middle = (15 * 60 + 30) * 4;
        pixels[middle..middle + 4].copy_from_slice(&[200, 200, 200, 0]);
        bubble(&mut pixels, 60, 30, 1.0);
        assert_eq!(pixels[middle..middle + 4], [200, 200, 200, 255]);
        assert_eq!(pixels[..4], [0; 4]);
    }

    #[test]
    fn solid_inside_clear_outside() {
        let mut capsule = Capsule::new(true);
        let mut frame = Frame::new(1.5);
        capsule.set_mode(Mode::Listening);
        frame.draw(&capsule, 1.5);
        let alpha = |f: &Frame, x: usize, y: usize| f.pixels[(y * f.width + x) * 4 + 3];
        assert_eq!((frame.width, frame.height), (168, 45));
        assert_eq!(alpha(&frame, 84, 22), 255);
        assert_eq!(alpha(&frame, 0, 0), 0);
        assert!(frame.pixels.chunks(4).all(|p| p[0] <= p[3]), "premultiplied");
        capsule.set_mode(Mode::Hidden);
        frame.draw(&capsule, 1.5);
        assert!(frame.pixels.iter().all(|&b| b == 0));
    }
}
