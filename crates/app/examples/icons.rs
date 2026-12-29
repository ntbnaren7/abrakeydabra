//! Writes the app icons into `assets/`. Run after changing `src/icon.rs`:
//! `cargo run --example icons`, then `scripts/bundle-mac.sh`.

use abrakeydabra::icon::{self, Look};
use std::fs;
use std::path::Path;

fn png(size: u32, rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, size, size);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().unwrap().write_image_data(rgba).unwrap();
    out
}

fn main() {
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");

    // macOS builds its .icns from a folder of these exact names.
    let set = assets.join("abra.iconset");
    fs::create_dir_all(&set).unwrap();
    for points in [16, 32, 128, 256, 512] {
        for (scale, suffix) in [(1, ""), (2, "@2x")] {
            let size = points * scale;
            fs::write(set.join(format!("icon_{points}x{points}{suffix}.png")), png(size, &icon::app(size, 0.1)))
                .unwrap();
        }
    }

    // A Windows .ico is a small directory followed by ordinary PNG files.
    let images: Vec<(u32, Vec<u8>)> = [16, 24, 32, 48, 256].map(|s| (s, png(s, &icon::app(s, 0.0)))).into();
    let mut ico = vec![0, 0, 1, 0, images.len() as u8, 0];
    let mut offset = 6 + 16 * images.len() as u32;
    for (size, data) in &images {
        let byte = if *size == 256 { 0 } else { *size as u8 };
        ico.extend([byte, byte, 0, 0, 1, 0, 32, 0]);
        ico.extend((data.len() as u32).to_le_bytes());
        ico.extend(offset.to_le_bytes());
        offset += data.len() as u32;
    }
    images.iter().for_each(|(_, data)| ico.extend(data));
    fs::write(assets.join("abra.ico"), ico).unwrap();

    // For looking at, not shipped.
    if let Some(dir) = std::env::args().nth(1) {
        for look in [Look::Off, Look::Ready, Look::Away] {
            for (system, mac) in [("mac", true), ("windows", false)] {
                fs::write(format!("{dir}/{look:?}-{system}.png"), png(144, &icon::tray(144, look, mac))).unwrap();
            }
        }
    }
}
