//! The wand, drawn from formulas instead of image files, so every size is
//! sharp and both systems show the same thing.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// No connection: a faint wand.
    Off,
    /// Connected; input stays here.
    Ready,
    /// This keyboard and pointer are on the other machine: the wand lights up.
    Casting,
}

type Color = [f64; 4];
const CLEAR: Color = [0.0; 4];
const WHITE: Color = [1.0, 1.0, 1.0, 1.0];
const VIOLET: Color = [0.55, 0.36, 0.96, 1.0];
const INDIGO: Color = [0.31, 0.20, 0.78, 1.0];

/// RGBA pixels for a tray icon. `mono` draws in black for macOS, which recolors
/// such "template" images to suit a light or dark menu bar.
pub fn tray(size: u32, look: Look, mono: bool) -> Vec<u8> {
    let ink = |alpha| if mono { [0.0, 0.0, 0.0, alpha] } else { [VIOLET[0], VIOLET[1], VIOLET[2], alpha] };
    match look {
        Look::Off => render(size, |x, y| if wand(x, y, 1.0) { ink(0.4) } else { CLEAR }),
        Look::Ready => render(size, |x, y| if wand(x, y, 1.0) { ink(1.0) } else { CLEAR }),
        Look::Casting => render(size, |x, y| badge(x, y, 0.0)),
    }
}

/// The app's own icon. macOS expects some empty space around it.
pub fn app(size: u32, margin: f64) -> Vec<u8> {
    render(size, |x, y| badge(x, y, margin))
}

/// A white wand on a rounded violet square.
fn badge(x: f64, y: f64, margin: f64) -> Color {
    let (x, y) = ((x - margin) / (1.0 - 2.0 * margin), (y - margin) / (1.0 - 2.0 * margin));
    let (r, dx, dy) = (0.23, (x - 0.5).abs() - 0.27, (y - 0.5).abs() - 0.27);
    if dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) > r {
        return CLEAR;
    }
    if wand(x, y, 0.72) {
        return WHITE;
    }
    let t = y.clamp(0.0, 1.0);
    std::array::from_fn(|i| VIOLET[i] * (1.0 - t) + INDIGO[i] * t)
}

/// Is this point (0..1 in each direction) part of the wand or its sparks?
fn wand(x: f64, y: f64, scale: f64) -> bool {
    let (x, y) = ((x - 0.5) / scale + 0.5, (y - 0.5) / scale + 0.5);
    let ((ax, ay), (bx, by)) = ((0.14, 0.86), (0.60, 0.40));
    let t = (((x - ax) * (bx - ax) + (y - ay) * (by - ay)) / ((bx - ax).powi(2) + (by - ay).powi(2))).clamp(0.0, 1.0);
    let stick = (x - ax - t * (bx - ax)).hypot(y - ay - t * (by - ay)) < 0.065;
    let gap = t > 0.70 && t < 0.79; // separates the tip from the handle
    // A four-pointed star: |x|^p + |y|^p with p below 1 curves inward.
    let star = |cx: f64, cy: f64, r: f64| ((x - cx).abs() / r).powf(0.6) + ((y - cy).abs() / r).powf(0.6) < 1.0;
    (stick && !gap) || star(0.77, 0.23, 0.23) || star(0.36, 0.22, 0.15) || star(0.80, 0.66, 0.15)
}

/// Average 25 points per pixel, which gives smooth edges.
fn render(size: u32, color: impl Fn(f64, f64) -> Color) -> Vec<u8> {
    const N: u32 = 5;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for py in 0..size {
        for px in 0..size {
            let mut sum = [0.0; 4];
            for i in 0..N * N {
                let at = |p: u32, s: u32| (p as f64 + (s as f64 + 0.5) / N as f64) / size as f64;
                let c = color(at(px, i % N), at(py, i / N));
                // Weight color by opacity, or edges pick up a dark rim.
                (0..3).for_each(|k| sum[k] += c[k] * c[3]);
                sum[3] += c[3];
            }
            let rgb = |k: usize| if sum[3] > 0.0 { sum[k] / sum[3] } else { 0.0 };
            out.extend([rgb(0), rgb(1), rgb(2), sum[3] / (N * N) as f64].map(|v| (v * 255.0).round() as u8));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_differ_and_have_the_right_size() {
        let of = |look| tray(32, look, true);
        assert_eq!(of(Look::Off).len(), 32 * 32 * 4);
        assert_ne!(of(Look::Off), of(Look::Ready));
        assert_ne!(of(Look::Ready), of(Look::Casting));
        // Template images must be black only.
        assert!(of(Look::Ready).chunks(4).all(|p| p[..3] == [0, 0, 0]));
    }
}
