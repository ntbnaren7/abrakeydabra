//! The logo, drawn from formulas instead of image files, so every size is
//! sharp and both systems show the same thing.
//!
//! A mouse pointer that is also the letter A. The left half is the Mac: soft,
//! whole and silver. The right half is Windows: crisp, blue and cut like a
//! window. `ui/logo.svg` and `ui/preview.js` draw the same shapes.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// No connection: a faint mark.
    Off,
    /// Connected; input stays here.
    Ready,
    /// This keyboard and pointer are on the other machine: a tile in that
    /// machine's color.
    Away,
}

type Color = [f64; 4];
const CLEAR: Color = [0.0; 4];
const WHITE: Color = rgb(0xFFFFFF);
/// The Mac's silver, dark enough to show up on a light taskbar.
const STEEL: Color = rgb(0x6B7080);
const BLUE: Color = rgb(0x1C86F5);

/// Colors from top to bottom.
type Fade = [Color; 2];

const fn rgb(hex: u32) -> Color {
    [((hex >> 16) & 255) as f64 / 255.0, ((hex >> 8) & 255) as f64 / 255.0, (hex & 255) as f64 / 255.0, 1.0]
}

/// RGBA pixels for the menu bar or tray. macOS wants plain black, a "template",
/// which it recolors to suit a light or dark menu bar. Windows does not, so
/// there the mark uses colors that show up on both.
pub fn tray(size: u32, look: Look, mac: bool) -> Vec<u8> {
    let (left, right) = match (look, mac) {
        (Look::Away, true) => return render(size, |x, y| tile(x, y, [BLUE; 2], [[WHITE; 2]; 2], 0.86)),
        (Look::Away, false) => return render(size, |x, y| tile(x, y, [STEEL; 2], [[WHITE; 2]; 2], 0.86)),
        (Look::Off, true) => ([0.0, 0.0, 0.0, 0.4], [0.0, 0.0, 0.0, 0.4]),
        (Look::Ready, true) => ([0.0, 0.0, 0.0, 1.0], [0.0, 0.0, 0.0, 1.0]),
        (Look::Off, false) => (rgb(0x8E8E99), rgb(0x8E8E99)),
        (Look::Ready, false) => (rgb(0x8E93A3), BLUE),
    };
    render(size, |x, y| match half((x - 0.5) * 80.0, (y - 0.5) * 80.0) {
        Some(0) => left,
        Some(_) => right,
        None => CLEAR,
    })
}

/// The app's own icon. macOS expects some empty space around it.
pub fn app(size: u32, margin: f64) -> Vec<u8> {
    let inner = 1.0 - 2.0 * margin;
    let night = [rgb(0x2B2C34), rgb(0x0E0E12)];
    let halves = [[WHITE, rgb(0xB0B3BF)], [rgb(0x54D1FF), rgb(0x0A6FE8)]];
    render(size, |x, y| tile((x - margin) / inner, (y - margin) / inner, night, halves, 0.926))
}

/// The mark on a rounded square that fills 0 to 1.
fn tile(x: f64, y: f64, back: Fade, halves: [Fade; 2], scale: f64) -> Color {
    const ROUND: f64 = 0.23;
    let (dx, dy) = ((x - 0.5).abs() - 0.5 + ROUND, (y - 0.5).abs() - 0.5 + ROUND);
    if dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) > ROUND {
        return CLEAR;
    }
    let my = (y - 0.5) * 100.0 / scale;
    match half((x - 0.5) * 100.0 / scale, my) {
        Some(i) => fade(halves[i], (my + 37.0) / 74.0),
        None => fade(back, y),
    }
}

fn fade([from, to]: Fade, t: f64) -> Color {
    let t = t.clamp(0.0, 1.0);
    std::array::from_fn(|i| from[i] * (1.0 - t) + to[i] * t)
}

/// Which half of the mark is at this point, if any? The mark is about 74 high
/// and wide, around (0, 0).
fn half(x: f64, y: f64) -> Option<usize> {
    if x < 0.0 {
        // The Mac half: a triangle with a generous rounding that shrinks
        // towards the tip.
        const CORNERS: [(f64, f64, f64); 4] =
            [(-4.6, -34.0, 2.6), (-27.9, 28.9, 7.6), (-5.0, -4.0, 3.0), (-4.6, -34.0, 2.6)];
        let round = CORNERS.windows(2).any(|c| {
            let ((ax, ay, ar), (bx, by, br)) = (c[0], c[1]);
            let t = ((x - ax) * (bx - ax) + (y - ay) * (by - ay)) / ((bx - ax).powi(2) + (by - ay).powi(2));
            let t = t.clamp(0.0, 1.0);
            (x - ax - t * (bx - ax)).hypot(y - ay - t * (by - ay)) < ar + t * (br - ar)
        });
        return (round || inside(x, y, &CORNERS.map(|(x, y, _)| (x, y)))).then_some(0);
    }
    // The Windows half: two panes.
    let upper = [(2.0, -36.5), (4.5, -36.5), (20.1, 0.7), (2.0, 0.7), (2.0, -36.5)];
    let lower = [(3.0, 3.3), (21.3, 3.3), (36.0, 36.5), (22.0, 36.5), (3.0, 3.3)];
    (inside(x, y, &upper) || inside(x, y, &lower)).then_some(1)
}

/// Count the edges to the right of the point: an odd number means inside.
fn inside(x: f64, y: f64, corners: &[(f64, f64)]) -> bool {
    let crossed = |c: &&[(f64, f64)]| {
        let ((ax, ay), (bx, by)) = (c[0], c[1]);
        (ay > y) != (by > y) && x < ax + (y - ay) / (by - ay) * (bx - ax)
    };
    corners.windows(2).filter(crossed).count() % 2 == 1
}

/// Average many points per pixel, which gives smooth edges.
fn render(size: u32, color: impl Fn(f64, f64) -> Color) -> Vec<u8> {
    let n = if size > 256 { 3 } else { 6 };
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for py in 0..size {
        for px in 0..size {
            let mut sum = [0.0; 4];
            for i in 0..n * n {
                let at = |p: u32, s: u32| (p as f64 + (s as f64 + 0.5) / n as f64) / size as f64;
                let c = color(at(px, i % n), at(py, i / n));
                // Weight color by opacity, or edges pick up a dark rim.
                (0..3).for_each(|k| sum[k] += c[k] * c[3]);
                sum[3] += c[3];
            }
            let rgb = |k: usize| if sum[3] > 0.0 { sum[k] / sum[3] } else { 0.0 };
            out.extend([rgb(0), rgb(1), rgb(2), sum[3] / (n * n) as f64].map(|v| (v * 255.0).round() as u8));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_differ_and_have_the_right_size() {
        for mac in [true, false] {
            let of = |look| tray(32, look, mac);
            assert_eq!(of(Look::Off).len(), 32 * 32 * 4);
            assert_ne!(of(Look::Off), of(Look::Ready));
            assert_ne!(of(Look::Ready), of(Look::Away));
        }
        // Template images must be black only.
        assert!(tray(32, Look::Ready, true).chunks(4).all(|p| p[..3] == [0, 0, 0]));
    }

    #[test]
    fn the_mark_has_a_whole_half_and_a_cut_half() {
        assert_eq!((half(-5.0, -20.0), half(5.0, -20.0)), (Some(0), Some(1)));
        assert_eq!((half(-28.0, 30.0), half(28.0, 30.0)), (Some(0), Some(1))); // feet
        assert_eq!((half(-10.0, 2.0), half(10.0, 2.0)), (Some(0), None)); // the cut
        assert_eq!((half(0.0, 0.0), half(0.0, 25.0)), (None, None)); // between them
    }
}
