//! Decides, for every key press and pointer event on *this* machine, whether it
//! stays here or goes to the other one.
//!
//! The OS hook calls straight into this and waits for the answer, so nothing
//! here may block: messages are only queued, never sent.

use crate::keys::{Hotkey, KeySet, Usage};
use crate::protocol::Message;
use std::sync::mpsc::Sender;

/// The few things the router needs from the operating system.
pub trait LocalMachine: Send {
    /// Freeze (and if possible hide) the local pointer.
    fn park_pointer(&mut self);
    fn unpark_pointer(&mut self);
    /// Is this key physically down, according to the OS?
    fn is_down(&self, key: Usage) -> bool;
}

/// What the hook should do with the event it is holding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Let local apps see it.
    Pass,
    /// Local apps must never know it happened.
    Swallow,
}

/// Where a key's press went. Its release must go to the same place, otherwise
/// one of the machines believes the key is held forever.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Route {
    Local,
    Remote,
    /// The hotkey itself: neither machine sees it.
    Eaten,
}

pub struct Router {
    local: Box<dyn LocalMachine>,
    hotkey: Hotkey,
    /// Queue to the network thread; `None` while disconnected.
    link: Option<Sender<Message>>,
    /// My input goes to the peer.
    controlling: bool,
    /// The peer's input comes to me.
    controlled: bool,
    keys: [Option<Route>; 256],
    buttons: [Option<Route>; 8],
    /// What the peer believes I am holding.
    sent_keys: KeySet,
    sent_buttons: u8,
    changed: Box<dyn Fn() + Send>,
}

impl Router {
    pub fn new(local: Box<dyn LocalMachine>, hotkey: Hotkey) -> Self {
        Router {
            local,
            hotkey,
            link: None,
            controlling: false,
            controlled: false,
            keys: [None; 256],
            buttons: [None; 8],
            sent_keys: KeySet::default(),
            sent_buttons: 0,
            changed: Box::new(|| {}),
        }
    }

    /// Call `f` whenever control moves, so a front end can redraw. It runs
    /// inside the input hook with the router locked: it may only post a note
    /// to another thread.
    pub fn on_change(&mut self, f: impl Fn() + Send + 'static) {
        self.changed = Box::new(f);
    }

    pub fn set_hotkey(&mut self, hotkey: Hotkey) {
        self.hotkey = hotkey;
    }

    /// Same as pressing the hotkey, for a menu item.
    pub fn switch(&mut self) {
        if self.link.is_some() {
            self.toggle();
        }
    }

    /// Tell the peer that it is no longer known here. False if it is not connected.
    pub fn forget(&mut self) -> bool {
        self.stop_controlling();
        self.send(Message::Forget);
        self.link.is_some()
    }

    pub fn is_controlling(&self) -> bool {
        self.controlling
    }
    pub fn is_controlled(&self) -> bool {
        self.controlled
    }

    // ---- events from the local keyboard and pointer ----

    pub fn on_key(&mut self, key: Usage, down: bool) -> Verdict {
        let slot = key as usize;
        if !down {
            return match self.keys[slot].take() {
                // An unknown release is for a key pressed before we were watching.
                None | Some(Route::Local) => Verdict::Pass,
                Some(Route::Eaten) => Verdict::Swallow,
                Some(Route::Remote) => {
                    if self.sent_keys.remove(key) {
                        self.send_keys();
                    }
                    Verdict::Swallow
                }
            };
        }

        if key == self.hotkey.key {
            self.forget_stale_keys();
        }
        if self.keys[slot].is_none() {
            let held = (0..=u8::MAX).filter(|k| self.keys[*k as usize].is_some()).collect();
            if self.link.is_some() && self.hotkey.matches(key, &held) {
                self.keys[slot] = Some(Route::Eaten);
                self.toggle();
            } else if self.controlling {
                self.keys[slot] = Some(Route::Remote);
                self.sent_keys.insert(key);
                self.send_keys();
            } else {
                self.keys[slot] = Some(Route::Local);
            }
        }
        // Otherwise it is auto-repeat, which follows the original press. It is
        // not forwarded: the receiver makes its own repeats at its own speed.
        verdict(self.keys[slot])
    }

    pub fn on_button(&mut self, button: u8, down: bool) -> Verdict {
        let Some(slot) = self.buttons.get_mut(button as usize) else {
            return if self.controlling { Verdict::Swallow } else { Verdict::Pass };
        };
        let bit = 1 << button;
        if down {
            *slot = Some(if self.controlling { Route::Remote } else { Route::Local });
            let v = verdict(*slot);
            if v == Verdict::Swallow {
                self.sent_buttons |= bit;
                self.send(Message::Buttons(self.sent_buttons));
            }
            return v;
        }
        let v = verdict(slot.take());
        if v == Verdict::Swallow && self.sent_buttons & bit != 0 {
            self.sent_buttons &= !bit;
            self.send(Message::Buttons(self.sent_buttons));
        }
        v
    }

    pub fn on_motion(&mut self, dx: f32, dy: f32) -> Verdict {
        self.on_pointer(Message::Motion { dx, dy }, dx, dy)
    }

    pub fn on_scroll(&mut self, dx: f32, dy: f32) -> Verdict {
        self.on_pointer(Message::Scroll { dx, dy }, dx, dy)
    }

    fn on_pointer(&mut self, msg: Message, dx: f32, dy: f32) -> Verdict {
        if !self.controlling {
            return Verdict::Pass;
        }
        if dx != 0.0 || dy != 0.0 {
            self.send(msg);
        }
        Verdict::Swallow
    }

    // ---- events from the network ----

    pub fn connected(&mut self, link: Sender<Message>) {
        self.link = Some(link);
    }

    /// Losing the link must always hand the keyboard back to its owner.
    pub fn disconnected(&mut self) {
        self.stop_controlling();
        self.link = None;
        self.controlled = false;
        (self.changed)();
    }

    /// The peer took control of this machine. If I was controlling the peer,
    /// I stop: the most recent switch wins. Without this rule each keyboard
    /// could end up typing on the opposite laptop.
    pub fn peer_entered(&mut self) {
        self.stop_controlling();
        self.controlled = true;
        (self.changed)();
    }

    pub fn peer_left(&mut self) {
        self.controlled = false;
        (self.changed)();
    }

    // ---- switching ----

    fn toggle(&mut self) {
        if self.controlling {
            self.stop_controlling();
        } else {
            self.controlling = true;
            self.local.park_pointer();
            self.send(Message::Enter);
            (self.changed)();
            log::info!("keyboard and pointer -> other machine");
        }
    }

    fn stop_controlling(&mut self) {
        if !self.controlling {
            return;
        }
        self.controlling = false;
        self.sent_keys = KeySet::default();
        self.sent_buttons = 0;
        self.send(Message::Leave);
        self.local.unpark_pointer();
        (self.changed)();
        log::info!("keyboard and pointer -> this machine");
    }

    /// We can miss a release: lock screens, UAC prompts and password fields
    /// all hide input from hooks. Ask the OS about keys we think are held here.
    /// That includes the hotkey's own key: if it seemed held, its next press would
    /// look like auto-repeat and do nothing.
    ///
    /// Only `Local` keys can be checked. Windows does not record keys that a
    /// hook swallowed, so it would wrongly report every `Remote` key as up, and
    /// the hotkey that brings you home would never match.
    fn forget_stale_keys(&mut self) {
        for k in 0..=u8::MAX {
            if self.keys[k as usize] == Some(Route::Local) && !self.local.is_down(k) {
                self.keys[k as usize] = None;
            }
        }
    }

    fn send_keys(&self) {
        self.send(Message::Keys(self.sent_keys.iter().collect()));
    }

    fn send(&self, msg: Message) {
        if let Some(link) = &self.link {
            // Fails only while the session is shutting down, which calls `disconnected`.
            let _ = link.send(msg);
        }
    }
}

fn verdict(route: Option<Route>) -> Verdict {
    match route {
        Some(Route::Remote | Route::Eaten) => Verdict::Swallow,
        Some(Route::Local) | None => Verdict::Pass,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::*;
    use std::sync::mpsc::{Receiver, channel};
    use std::sync::{Arc, Mutex};

    const A: Usage = 0x04;
    const SPACE: Usage = 0x2C;

    #[derive(Default)]
    struct State {
        parked: bool,
        down: KeySet,
    }
    struct Fake(Arc<Mutex<State>>);
    impl LocalMachine for Fake {
        fn park_pointer(&mut self) {
            self.0.lock().unwrap().parked = true;
        }
        fn unpark_pointer(&mut self) {
            self.0.lock().unwrap().parked = false;
        }
        fn is_down(&self, key: Usage) -> bool {
            self.0.lock().unwrap().down.contains(key)
        }
    }

    struct Rig {
        router: Router,
        state: Arc<Mutex<State>>,
        rx: Receiver<Message>,
    }

    impl Rig {
        fn new() -> Self {
            let state = Arc::new(Mutex::new(State::default()));
            let mut router = Router::new(Box::new(Fake(state.clone())), Hotkey::parse("ctrl+alt+space").unwrap());
            let (tx, rx) = channel();
            router.connected(tx);
            Rig { router, state, rx }
        }
        /// Behaves like Windows: the OS only records keys that were not swallowed.
        fn key(&mut self, k: Usage, down: bool) -> Verdict {
            let v = self.router.on_key(k, down);
            let mut s = self.state.lock().unwrap();
            if down && v == Verdict::Pass {
                s.down.insert(k);
            } else if !down {
                s.down.remove(k);
            }
            v
        }
        fn press_hotkey(&mut self) {
            self.key(L_CTRL, true);
            self.key(L_ALT, true);
            assert_eq!(self.key(SPACE, true), Verdict::Swallow);
            assert_eq!(self.key(SPACE, false), Verdict::Swallow);
            self.key(L_ALT, false);
            self.key(L_CTRL, false);
        }
        fn sent(&self) -> Vec<Message> {
            self.rx.try_iter().collect()
        }
    }

    #[test]
    fn local_by_default() {
        let mut r = Rig::new();
        assert_eq!(r.key(A, true), Verdict::Pass);
        assert_eq!(r.key(A, false), Verdict::Pass);
        assert_eq!(r.router.on_motion(1.0, 1.0), Verdict::Pass);
        assert_eq!(r.sent(), vec![]);
    }

    #[test]
    fn hotkey_goes_there_and_back() {
        let mut r = Rig::new();
        r.press_hotkey();
        assert!(r.router.is_controlling() && r.state.lock().unwrap().parked);
        assert_eq!(r.sent(), vec![Message::Enter]);

        assert_eq!(r.key(A, true), Verdict::Swallow);
        assert_eq!(r.key(A, true), Verdict::Swallow); // auto-repeat, not forwarded
        assert_eq!(r.key(A, false), Verdict::Swallow);
        assert_eq!(r.sent(), vec![Message::Keys(vec![A]), Message::Keys(vec![])]);

        r.press_hotkey();
        assert!(!r.router.is_controlling() && !r.state.lock().unwrap().parked);
        assert_eq!(r.sent().last(), Some(&Message::Leave));
        assert_eq!(r.key(A, true), Verdict::Pass);
    }

    #[test]
    fn releases_follow_their_presses() {
        let mut r = Rig::new();
        // Modifiers pressed here before the switch must be released here.
        r.key(L_CTRL, true);
        r.key(L_ALT, true);
        r.key(SPACE, true);
        assert!(r.router.is_controlling());
        assert_eq!(r.key(L_ALT, false), Verdict::Pass);
        assert_eq!(r.key(L_CTRL, false), Verdict::Pass);
        r.key(SPACE, false);
        assert_eq!(r.sent(), vec![Message::Enter]);

        // And a key pressed over there never leaks its release to local apps.
        r.key(A, true);
        r.router.disconnected();
        assert_eq!(r.key(A, false), Verdict::Swallow);
    }

    #[test]
    fn hotkey_survives_a_missed_release() {
        let mut r = Rig::new();
        // Win+L: the lock screen hides both releases from us.
        r.key(L_GUI, true);
        r.key(0x0F, true);
        r.state.lock().unwrap().down = KeySet::default();
        r.press_hotkey();
        assert!(r.router.is_controlling());
        r.sent();
        assert_eq!(r.key(0x0F, true), Verdict::Swallow); // L now goes to the peer
        assert_eq!(r.sent(), vec![Message::Keys(vec![0x0F])]);
    }

    #[test]
    fn hotkey_survives_a_missed_release_of_its_own_key() {
        let mut r = Rig::new();
        r.key(SPACE, true);
        r.state.lock().unwrap().down = KeySet::default();
        r.press_hotkey();
        assert!(r.router.is_controlling());
    }

    #[test]
    fn a_held_space_does_not_switch() {
        let mut r = Rig::new();
        r.key(SPACE, true);
        r.key(L_CTRL, true);
        r.key(L_ALT, true);
        assert_eq!(r.key(SPACE, true), Verdict::Pass); // auto-repeat
        assert!(!r.router.is_controlling());
    }

    #[test]
    fn hotkey_does_nothing_without_a_peer() {
        let mut r = Rig::new();
        r.router.disconnected();
        r.key(L_CTRL, true);
        r.key(L_ALT, true);
        assert_eq!(r.key(SPACE, true), Verdict::Pass);
        assert!(!r.router.is_controlling());
    }

    #[test]
    fn menu_switch_and_notifications() {
        let mut r = Rig::new();
        let count = Arc::new(Mutex::new(0));
        let c = count.clone();
        r.router.on_change(move || *c.lock().unwrap() += 1);
        r.router.switch();
        assert!(r.router.is_controlling());
        r.router.set_hotkey(Hotkey::parse("f19").unwrap());
        r.key(0x6E, true);
        assert!(!r.router.is_controlling());
        assert_eq!(*count.lock().unwrap(), 2);
        r.router.disconnected();
        r.router.switch();
        assert!(!r.router.is_controlling());
    }

    #[test]
    fn latest_switch_wins() {
        let mut r = Rig::new();
        r.press_hotkey();
        r.router.peer_entered();
        assert!(!r.router.is_controlling() && r.router.is_controlled());
        assert_eq!(r.sent(), vec![Message::Enter, Message::Leave]);
    }

    #[test]
    fn dragging_across_the_switch() {
        let mut r = Rig::new();
        assert_eq!(r.router.on_button(0, true), Verdict::Pass);
        r.press_hotkey();
        assert_eq!(r.router.on_button(0, false), Verdict::Pass);
        assert_eq!(r.router.on_button(1, true), Verdict::Swallow);
        assert_eq!(r.router.on_button(1, false), Verdict::Swallow);
        assert_eq!(r.sent(), vec![Message::Enter, Message::Buttons(2), Message::Buttons(0)]);
    }
}
