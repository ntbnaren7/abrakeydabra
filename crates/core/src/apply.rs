//! The receiving end: turns "these keys are held" into presses, releases and
//! auto-repeat on this machine.

use crate::keys::{CAPS_LOCK, KeySet, NUM_LOCK, Usage, is_modifier, swap_ctrl_gui};
use crate::protocol::Message;
use std::time::{Duration, Instant};

/// Creates input that local apps cannot tell from the real thing.
pub trait Injector {
    fn key(&mut self, key: Usage, down: bool, repeat: bool);
    fn button(&mut self, button: u8, down: bool);
    fn motion(&mut self, dx: f64, dy: f64);
    fn scroll(&mut self, dx: f64, dy: f64);
    /// (delay before the first repeat, time between repeats), from user settings.
    fn repeat_timing(&self) -> (Duration, Duration);
}

pub struct Applier<I> {
    pub injector: I,
    pub swap_ctrl_cmd: bool,
    pub pointer_speed: f64,
    pub scroll_speed: f64,
    held: KeySet,
    buttons: u8,
    repeat: Option<(Usage, Instant)>,
}

impl<I: Injector> Applier<I> {
    pub fn new(injector: I) -> Self {
        Applier {
            injector,
            swap_ctrl_cmd: false,
            pointer_speed: 1.0,
            scroll_speed: 1.0,
            held: KeySet::default(),
            buttons: 0,
            repeat: None,
        }
    }

    pub fn apply(&mut self, msg: &Message, now: Instant) {
        match msg {
            Message::Keys(keys) => {
                let swap = self.swap_ctrl_cmd;
                self.set_keys(keys.iter().map(|k| if swap { swap_ctrl_gui(*k) } else { *k }).collect(), now);
            }
            Message::Buttons(b) => self.set_buttons(*b),
            Message::Motion { dx, dy } if dx.is_finite() && dy.is_finite() => {
                self.injector.motion(*dx as f64 * self.pointer_speed, *dy as f64 * self.pointer_speed)
            }
            Message::Scroll { dx, dy } if dx.is_finite() && dy.is_finite() => {
                self.injector.scroll(*dx as f64 * self.scroll_speed, *dy as f64 * self.scroll_speed)
            }
            _ => {}
        }
    }

    /// Let go of everything. Called when the peer leaves or the link drops.
    pub fn release_all(&mut self, now: Instant) {
        self.set_keys(KeySet::default(), now);
        self.set_buttons(0);
    }

    /// When `tick` next has something to do.
    pub fn next_repeat(&self) -> Option<Instant> {
        self.repeat.map(|(_, at)| at)
    }

    pub fn tick(&mut self, now: Instant) {
        if let Some((key, at)) = self.repeat
            && now >= at
        {
            self.injector.key(key, true, true);
            self.repeat = Some((key, now + self.injector.repeat_timing().1));
        }
    }

    fn set_keys(&mut self, want: KeySet, now: Instant) {
        let old = std::mem::replace(&mut self.held, want);
        for k in old.iter().filter(|k| !want.contains(*k)) {
            self.injector.key(k, false, false);
            if self.repeat.is_some_and(|(r, _)| r == k) {
                self.repeat = None;
            }
        }
        // Modifiers first, in case a modifier and a key arrive together.
        let new = |k: &Usage| !old.contains(*k);
        for k in want.iter().filter(new).filter(|k| is_modifier(*k)) {
            self.injector.key(k, true, false);
        }
        for k in want.iter().filter(new).filter(|k| !is_modifier(*k)) {
            self.injector.key(k, true, false);
            if k != CAPS_LOCK && k != NUM_LOCK {
                self.repeat = Some((k, now + self.injector.repeat_timing().0));
            }
        }
    }

    fn set_buttons(&mut self, want: u8) {
        let changed = std::mem::replace(&mut self.buttons, want) ^ want;
        for b in (0..8).filter(|b| changed & (1 << b) != 0) {
            self.injector.button(b, want & (1 << b) != 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::{L_CTRL, L_GUI};

    #[derive(Default)]
    struct Log(Vec<String>);
    impl Injector for Log {
        fn key(&mut self, key: Usage, down: bool, repeat: bool) {
            self.0.push(format!(
                "{}{key:x}",
                if repeat {
                    "~"
                } else if down {
                    "+"
                } else {
                    "-"
                }
            ));
        }
        fn button(&mut self, b: u8, down: bool) {
            self.0.push(format!("{}b{b}", if down { "+" } else { "-" }));
        }
        fn motion(&mut self, dx: f64, dy: f64) {
            self.0.push(format!("m{dx},{dy}"));
        }
        fn scroll(&mut self, _: f64, _: f64) {}
        fn repeat_timing(&self) -> (Duration, Duration) {
            (Duration::from_millis(500), Duration::from_millis(30))
        }
    }
    fn take(a: &mut Applier<Log>) -> String {
        std::mem::take(&mut a.injector.0).join(" ")
    }

    #[test]
    fn diffs_snapshots_and_heals() {
        let (mut a, t) = (Applier::new(Log::default()), Instant::now());
        a.apply(&Message::Keys(vec![0x04, L_CTRL]), t);
        assert_eq!(take(&mut a), "+e0 +4");
        // The snapshot in which 4 was released never arrived; the next one fixes it.
        a.apply(&Message::Keys(vec![0x05]), t);
        assert_eq!(take(&mut a), "-4 -e0 +5");
    }

    #[test]
    fn cmd_c_becomes_ctrl_c() {
        let (mut a, t) = (Applier::new(Log::default()), Instant::now());
        a.swap_ctrl_cmd = true;
        a.apply(&Message::Keys(vec![L_GUI, 0x06]), t);
        assert_eq!(take(&mut a), "+e0 +6");
    }

    #[test]
    fn repeats_until_released() {
        let (mut a, t) = (Applier::new(Log::default()), Instant::now());
        let ms = |n| t + Duration::from_millis(n);
        a.apply(&Message::Keys(vec![0x04]), t);
        a.tick(ms(499));
        assert_eq!(take(&mut a), "+4");
        a.tick(ms(500));
        a.tick(ms(510));
        a.tick(ms(530));
        assert_eq!(take(&mut a), "~4 ~4");
        a.release_all(ms(540));
        a.tick(ms(900));
        assert_eq!(take(&mut a), "-4");
    }

    #[test]
    fn leaving_releases_buttons_too() {
        let (mut a, t) = (Applier::new(Log::default()), Instant::now());
        a.apply(&Message::Buttons(0b101), t);
        a.release_all(t);
        assert_eq!(take(&mut a), "+b0 +b2 -b0 -b2");
        a.apply(&Message::Motion { dx: f32::NAN, dy: 0.0 }, t);
        assert_eq!(take(&mut a), "");
    }
}
