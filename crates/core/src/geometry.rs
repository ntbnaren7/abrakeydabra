//! Keeping the pointer on a screen that exists.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

/// Monitors of different sizes leave gaps in the desktop. If `p` lands in one,
/// return the closest point that is on a real monitor.
pub fn clamp_to_screens(screens: &[Rect], p: (f64, f64)) -> (f64, f64) {
    screens
        .iter()
        .map(|r| (p.0.clamp(r.left, r.right - 1.0), p.1.clamp(r.top, r.bottom - 1.0)))
        .min_by(|a, b| distance(*a, p).total_cmp(&distance(*b, p)))
        .unwrap_or(p)
}

fn distance(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_on_a_real_screen() {
        let big = Rect { left: 0.0, top: 0.0, right: 1920.0, bottom: 1080.0 };
        let small = Rect { left: 1920.0, top: 0.0, right: 3200.0, bottom: 720.0 };
        let screens = [big, small];
        assert_eq!(clamp_to_screens(&screens, (2000.0, 100.0)), (2000.0, 100.0));
        assert_eq!(clamp_to_screens(&screens, (-50.0, 5000.0)), (0.0, 1079.0));
        // Below the small screen: a gap, nearest real point is its bottom edge.
        assert_eq!(clamp_to_screens(&screens, (2500.0, 800.0)), (2500.0, 719.0));
        assert_eq!(clamp_to_screens(&[], (7.0, 8.0)), (7.0, 8.0));
    }
}
