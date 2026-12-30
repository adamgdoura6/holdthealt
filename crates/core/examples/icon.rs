//! Writes the app's icon file: `cargo run -p holdthealt-core --example icon -- installer/holdthealt.ico`
use holdthealt_core::capsule::icon;

fn main() {
    const SIZES: [usize; 7] = [16, 20, 24, 32, 48, 64, 256];
    let pictures = SIZES.map(|size| {
        let mut out = Vec::new();
        for value in [40, size as u32, size as u32 * 2] {
            out.extend_from_slice(&value.to_le_bytes());
        }
        out.extend_from_slice(&[1, 0, 32, 0]);
        out.extend_from_slice(&[0; 24]);
        // Rows from the bottom, and unlike in windows the colour is not multiplied by the alpha.
        for row in icon(size).chunks(size * 4).rev() {
            for p in row.as_chunks::<4>().0 {
                let plain = (p[0] as u32 * 255).checked_div(p[3] as u32).unwrap_or(0).min(255) as u8;
                out.extend_from_slice(&[plain, plain, plain, p[3]]);
            }
        }
        // The old one-bit mask, unused with alpha, padded to 4 bytes a row.
        out.resize(out.len() + size.div_ceil(32) * 4 * size, 0);
        out
    });
    let mut file = vec![0, 0, 1, 0, SIZES.len() as u8, 0];
    let mut at = 6 + 16 * SIZES.len();
    for (size, picture) in SIZES.iter().zip(&pictures) {
        file.extend_from_slice(&[*size as u8, *size as u8, 0, 0, 1, 0, 32, 0]); // 256 is written as 0
        file.extend_from_slice(&(picture.len() as u32).to_le_bytes());
        file.extend_from_slice(&(at as u32).to_le_bytes());
        at += picture.len();
    }
    file.extend(pictures.concat());
    std::fs::write(std::env::args().nth(1).expect("output path"), file).unwrap();
}
