//! The logo, drawn from formulas instead of image files, so every size is
//! sharp and both systems show the same thing.
//!
//! A mouse pointer that is also the letter A. The left half is the Mac: soft,
//! whole and silver. The right half is Windows: crisp, blue and cut like a
//! window. They meet at the slanted seam that also divides the panel.
//! `ui/logo.svg` and `ui/preview.js` draw the same shapes.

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

/// From one color to another.
type Fade = [Color; 2];

const fn rgb(hex: u32) -> Color {
    [((hex >> 16) & 255) as f64 / 255.0, ((hex >> 8) & 255) as f64 / 255.0, (hex & 255) as f64 / 255.0, 1.0]
}

/// RGBA pixels for the menu bar or tray. macOS wants plain black, a "template",
/// which it recolors to suit a light or dark menu bar. Windows does not, so
/// there the mark uses colors that show up on both.
pub fn tray(size: u32, look: Look, mac: bool) -> Vec<u8> {
    let (left, right) = match (look, mac) {
        (Look::Away, true) => return render(size, |x, y| tile(x, y, BLUE)),
        (Look::Away, false) => return render(size, |x, y| tile(x, y, STEEL)),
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
    render(size, |x, y| {
        let (x, y) = ((x - margin) / inner, (y - margin) / inner);
        if in_tile(x, y) { slabs((x - 0.5) * 108.0, (y - 0.5) * 108.0) } else { CLEAR }
    })
}

/// Where the words of the note begin, what comes after them, and its height.
pub const NOTE: (f64, f64, f64) = (37.0, 16.0, 38.0);

/// What is behind the words of the note that says who is in control: a slab in
/// the color of that computer, with its pointer. `ui/panel.css` has the same.
pub fn note(width: f64, scale: f64, round: f64, mac: bool) -> Vec<u8> {
    let height = NOTE.2;
    let stops: &[(f64, u32)] = if mac {
        &[(0.3, 0xFBFBFD), (0.7, 0xCFD2DB), (1.0, 0xB4B8C5)]
    } else {
        &[(0.0, 0x2EA2FB), (0.45, 0x1169E3), (1.0, 0x0A4FC4)]
    };
    // 110 degrees, the way a browser measures it.
    let (sin, cos) = 110f64.to_radians().sin_cos();
    let long = width * sin.abs() + height * cos.abs();
    let slab = |x: f64, y: f64| {
        let t = ((x - width / 2.0) * sin - (y - height / 2.0) * cos) / long + 0.5;
        let next = stops.iter().position(|s| s.0 > t).unwrap_or(stops.len());
        let (from, to) = (stops[next.saturating_sub(1)], stops[next.min(stops.len() - 1)]);
        fade([rgb(from.1), rgb(to.1)], if to.0 > from.0 { (t - from.0) / (to.0 - from.0) } else { 0.0 })
    };
    const POINTER: [(f64, f64); 8] =
        [(5.5, 2.5), (5.5, 19.2), (9.6, 15.3), (12.3, 21.4), (15.3, 20.1), (12.6, 14.1), (18.0, 14.1), (5.5, 2.5)];
    let (fill, line) = if mac { (rgb(0x0D0E12), WHITE) } else { (WHITE, rgb(0x0D0E12)) };
    let pixels = |points: f64| (points * scale).round() as u32;
    draw((pixels(width), pixels(height)), scale, 4, |x, y| {
        let (dx, dy) = ((x - width / 2.0).abs() - width / 2.0 + round, (y - height / 2.0).abs() - height / 2.0 + round);
        if dx.max(0.0).hypot(dy.max(0.0)) > round {
            return CLEAR;
        }
        // The pointer is 20 points high here and drawn on a grid of 24.
        let (px, py) = ((x - 10.0) * 1.2, (y - 9.0) * 1.2);
        let near = POINTER.windows(2).any(|c| to_line((px, py), c[0], c[1]) < 0.75);
        match inside(px, py, &POINTER) {
            _ if near => line,
            true => fill,
            false => slab(x, y),
        }
    })
}

fn to_line((x, y): (f64, f64), (ax, ay): (f64, f64), (bx, by): (f64, f64)) -> f64 {
    let t = ((x - ax) * (bx - ax) + (y - ay) * (by - ay)) / ((bx - ax).powi(2) + (by - ay).powi(2));
    let t = t.clamp(0.0, 1.0);
    (x - ax - t * (bx - ax)).hypot(y - ay - t * (by - ay))
}

/// The two halves of the panel, silver and blue glass, with the mark on them:
/// black on the Mac's side and white on the other, like the pointers of the two
/// systems. The tile is 108 wide and high, around (0, 0).
fn slabs(x: f64, y: f64) -> Color {
    const NIGHT: Color = rgb(0x0B0C10);
    const GAP: f64 = 1.5;
    if let Some(side) = half(x / 1.04, y / 1.04) {
        return [rgb(0x0D0E12), WHITE][side];
    }
    let across = |x0: f64, y0: f64, w: f64, h: f64| ((x - x0) / w + (y - y0) / h) / 2.0;
    let edge = x - seam(y);
    if edge > GAP {
        // Glass, with one cut that runs on through the mark.
        return match y {
            y if y < 0.7 => fade([rgb(0x5FD2FF), rgb(0x1B86F5)], across(0.0, -54.0, 54.0, 55.0)),
            y if y > 3.3 => fade([rgb(0x2388F4), rgb(0x0747B8)], across(-10.0, 3.0, 64.0, 51.0)),
            _ => NIGHT,
        };
    }
    // Silver, with soft corners at the seam and the curves of a landscape.
    const ROUND: f64 = 13.0;
    let (dx, dy) = (edge + GAP + ROUND, y.abs() - 54.0 + ROUND);
    if edge > -GAP || (dx > 0.0 && dy > 0.0 && dx.hypot(dy) > ROUND) {
        return NIGHT;
    }
    let hill = |cx: f64, cy: f64, r: f64| (x - cx).hypot(y - cy) < r;
    match () {
        _ if hill(2.0, 92.0, 50.0) => fade([WHITE, rgb(0xC9CDD7)], across(-48.0, 42.0, 100.0, 100.0)),
        _ if hill(-40.0, 66.0, 54.0) => fade([rgb(0xECEEF2), rgb(0xAEB3C2)], across(-94.0, 12.0, 108.0, 108.0)),
        _ => fade([rgb(0xE8EAEF), rgb(0xA3A8B8)], across(-54.0, -54.0, 65.0, 108.0)),
    }
}

/// Where the two halves meet. It leans like the seam of the panel.
fn seam(y: f64) -> f64 {
    -0.2126 * y
}

/// The white mark on a tile of one color.
fn tile(x: f64, y: f64, back: Color) -> Color {
    const SCALE: f64 = 0.86;
    match half((x - 0.5) * 100.0 / SCALE, (y - 0.5) * 100.0 / SCALE) {
        _ if !in_tile(x, y) => CLEAR,
        Some(_) => WHITE,
        None => back,
    }
}

/// A rounded square that fills 0 to 1.
fn in_tile(x: f64, y: f64) -> bool {
    const ROUND: f64 = 0.23;
    let (dx, dy) = ((x - 0.5).abs() - 0.5 + ROUND, (y - 0.5).abs() - 0.5 + ROUND);
    dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) <= ROUND
}

fn fade([from, to]: Fade, t: f64) -> Color {
    let t = t.clamp(0.0, 1.0);
    std::array::from_fn(|i| from[i] * (1.0 - t) + to[i] * t)
}

/// Which half of the mark is at this point, if any? The mark is about 74 high
/// and wide, around (0, 0).
fn half(x: f64, y: f64) -> Option<usize> {
    if x < seam(y) {
        // The Mac half: a triangle with a generous rounding that shrinks
        // towards the tip.
        const CORNERS: [(f64, f64, f64); 4] =
            [(1.6, -34.6, 2.6), (-27.0, 28.9, 7.6), (-5.6, -2.5, 3.0), (1.6, -34.6, 2.6)];
        let round = CORNERS.windows(2).any(|c| {
            let ((ax, ay, ar), (bx, by, br)) = (c[0], c[1]);
            let t = ((x - ax) * (bx - ax) + (y - ay) * (by - ay)) / ((bx - ax).powi(2) + (by - ay).powi(2));
            let t = t.clamp(0.0, 1.0);
            (x - ax - t * (bx - ax)).hypot(y - ay - t * (by - ay)) < ar + t * (br - ar)
        });
        return (round || inside(x, y, &CORNERS.map(|(x, y, _)| (x, y)))).then_some(0);
    }
    // The Windows half: two panes.
    let upper = [(11.16, -36.5), (13.8, -36.5), (22.0, 0.7), (3.25, 0.7), (11.16, -36.5)];
    let lower = [(3.2, 3.3), (23.0, 3.3), (36.0, 36.5), (22.0, 36.5), (3.2, 3.3)];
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

/// A picture that is as wide as it is high, and measured from 0 to 1.
fn render(size: u32, color: impl Fn(f64, f64) -> Color) -> Vec<u8> {
    let n = if size > 256 { 3 } else { 6 };
    draw((size, size), size as f64, n, color)
}

/// Average many points per pixel, which gives smooth edges. `unit` is how many
/// pixels a distance of 1 is.
fn draw((width, height): (u32, u32), unit: f64, n: u32, color: impl Fn(f64, f64) -> Color) -> Vec<u8> {
    let mut out = Vec::with_capacity((width * height * 4) as usize);
    for py in 0..height {
        for px in 0..width {
            let mut sum = [0.0; 4];
            for i in 0..n * n {
                let at = |p: u32, s: u32| (p as f64 + (s as f64 + 0.5) / n as f64) / unit;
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
    fn the_note_is_a_slab_with_round_corners_and_a_pointer() {
        let (w, h) = (300, 76);
        for mac in [true, false] {
            let image = note(150.0, 2.0, 8.0, mac);
            assert_eq!(image.len(), w * h * 4);
            let at = |x: usize, y: usize| &image[(y * w + x) * 4..][..4];
            assert_eq!(at(0, 0)[3], 0);
            assert_eq!(at(w / 2, h / 2)[3], 255);
            assert_eq!(at(34, 38)[..3], if mac { [13, 14, 18] } else { [255; 3] }, "inside the pointer");
        }
    }

    #[test]
    fn the_mark_has_a_whole_half_and_a_cut_half() {
        assert_eq!((half(-3.0, -20.0), half(12.0, -20.0)), (Some(0), Some(1)));
        assert_eq!((half(-28.0, 30.0), half(28.0, 30.0)), (Some(0), Some(1))); // feet
        assert_eq!((half(-10.0, 2.0), half(10.0, 2.0)), (Some(0), None)); // the cut
        assert_eq!((half(0.0, 0.0), half(0.0, 25.0)), (None, None)); // between them
    }
}
