//! macOS: capture with a CGEventTap, inject with CGEventPost.

use super::MAGIC;
use abrakeydabra_core::apply::Injector;
use abrakeydabra_core::geometry::{Rect, clamp_to_screens};
use abrakeydabra_core::keys::*;
use abrakeydabra_core::protocol::Os;
use abrakeydabra_core::router::{LocalMachine, Router, Verdict};
use anyhow::{Context, Result, bail};
use core_foundation::base::{CFType, CFTypeRef, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::CFDictionary;
use core_foundation::mach_port::CFMachPortRef;
use core_foundation::number::CFNumber;
use core_foundation::runloop::{CFRunLoop, CFRunLoopRunResult, kCFRunLoopCommonModes, kCFRunLoopDefaultMode};
use core_foundation::string::{CFString, CFStringRef};
use core_graphics::display::CGDisplay;
use core_graphics::event::*;
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use core_graphics::geometry::CGPoint;
use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::{Arc, Mutex, Once};
use std::time::{Duration, Instant};

pub const OS: Os = Os::Mac;

/// Wheel units (1/120 notch) per point of trackpad scrolling: one notch of a
/// PC wheel equals 40 points.
const WHEEL_PER_POINT: f64 = 3.0;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventTapEnable(tap: CFMachPortRef, enable: bool);
    fn CGGetEventTapList(room: u32, taps: *mut TapInfo, count: *mut u32) -> i32;
    fn CGEventSourceKeyState(state: i32, key: u16) -> bool;
    fn CGEventSourceSetLocalEventsSuppressionInterval(source: *mut c_void, seconds: f64);
    // Private, but the only way for a background app to hide the pointer.
    fn _CGSDefaultConnection() -> i32;
    fn CGSSetConnectionProperty(me: i32, target: i32, key: CFStringRef, value: CFTypeRef) -> i32;
}

/// What macOS tells about an event tap (`CGEventTapInformation`).
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct TapInfo {
    id: u32,
    location: u32,
    options: u32,
    events: u64,
    owner: i32,
    target: i32,
    enabled: bool,
    latency: [f32; 3],
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> bool;
    fn AXIsProcessTrustedWithOptions(options: CFTypeRef) -> bool;
}

unsafe extern "C" {
    fn _exit(code: i32) -> !;
}

type Notified = extern "C" fn(*mut c_void, *mut c_void, CFStringRef, *const c_void, *const c_void);

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFNotificationCenterGetDistributedCenter() -> *mut c_void;
    fn CFNotificationCenterAddObserver(
        center: *mut c_void,
        me: *const c_void,
        call: Notified,
        name: CFStringRef,
        object: *const c_void,
        when_suspended: isize,
    );
    static kCFPreferencesAnyApplication: CFStringRef;
    fn CFPreferencesCopyAppValue(key: CFStringRef, app: CFStringRef) -> CFTypeRef;
}

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOServiceMatching(name: *const std::ffi::c_char) -> *mut c_void;
    fn IOServiceGetMatchingService(port: u32, matching: *mut c_void) -> u32;
    fn IOServiceOpen(service: u32, task: u32, kind: u32, connection: *mut u32) -> i32;
    fn IOServiceClose(connection: u32) -> i32;
    fn IOObjectRelease(object: u32) -> i32;
    fn IOHIDGetModifierLockState(connection: u32, which: i32, state: *mut bool) -> i32;
    fn IOHIDSetModifierLockState(connection: u32, which: i32, state: bool) -> i32;
    static mach_task_self_: u32;
}

pub fn machine_name() -> String {
    std::process::Command::new("scutil")
        .args(["--get", "LocalHostName"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .map_or("mac".into(), |s| s + ".local")
}

/// Check permissions before anything else, since macOS reports a missing one
/// only as "the tap could not be created".
pub fn prepare() -> Result<()> {
    let Some(missing) = missing_permission() else { return Ok(()) };
    if missing == ACCESSIBILITY {
        // Only this one, and not Input Monitoring: Accessibility covers it, and
        // asking puts a switch that is off into that list, which takes it away.
        let ask = CFString::from_static_string("AXTrustedCheckOptionPrompt");
        let options = CFDictionary::from_CFType_pairs(&[(ask, CFBoolean::true_value())]);
        unsafe { AXIsProcessTrustedWithOptions(options.as_CFTypeRef()) };
    }
    bail!(
        "macOS has not allowed this yet. In System Settings > Privacy & Security, turn on {missing} \
         for Abrakeydabra, or for the terminal you ran it from."
    )
}

pub const INPUT_MONITORING: &str = "Input Monitoring";
pub const ACCESSIBILITY: &str = "Accessibility";

/// The permission that is missing, as System Settings calls it.
///
/// Accessibility is enough, unless this app is in the list of Input Monitoring
/// and switched off there. Then macOS lets us have a tap, says nothing, and
/// leaves the keys out: the pointer works and the hotkey is dead. That can only
/// be seen with Accessibility on; before, macOS says no to everything.
pub fn missing_permission() -> Option<&'static str> {
    use CGEventType::*;
    // A running app can get an old answer to a question, so this also tries it,
    // first with a tap for no events at all.
    if !unsafe { AXIsProcessTrusted() } || try_tap(vec![]).is_none() {
        return Some(ACCESSIBILITY);
    }
    let running = !TAP.load(Ordering::Acquire).is_null();
    let _tap = if running { None } else { try_tap(vec![KeyDown, KeyUp]) };
    (!gets_keys()).then_some(INPUT_MONITORING)
}

/// May we watch and hold back input?
fn allowed() -> bool {
    missing_permission().is_none()
}

fn try_tap(events: Vec<CGEventType>) -> Option<CGEventTap<'static>> {
    CGEventTap::new(
        CGEventTapLocation::Session,
        CGEventTapPlacement::TailAppendEventTap,
        CGEventTapOptions::Default,
        events,
        |_, _, _| CallbackResult::Keep,
    )
    .ok()
}

/// Does macOS give key presses to a tap of this process?
fn gets_keys() -> bool {
    let mut taps = [TapInfo::default(); 64];
    let mut count = 0;
    let result = unsafe { CGGetEventTapList(taps.len() as u32, taps.as_mut_ptr(), &mut count) };
    let ours: Vec<_> = taps.iter().take(count as usize).filter(|t| t.owner as u32 == std::process::id()).collect();
    if result != 0 || ours.is_empty() {
        return true; // it did not say
    }
    let key_down = 1 << CGEventType::KeyDown as u64;
    ours.iter().any(|t| t.events & key_down != 0)
}

// ---- the local pointer and keyboard ----

#[derive(Default)]
pub struct Local {
    caps_before: Option<bool>,
}

impl LocalMachine for Local {
    fn park_pointer(&mut self) {
        self.caps_before = caps_lock(None);
        unsafe {
            let key = CFString::from_static_string("SetsCursorInBackground");
            let me = _CGSDefaultConnection();
            CGSSetConnectionProperty(me, me, key.as_concrete_TypeRef(), CFBoolean::true_value().as_CFTypeRef());
        }
        let _ = CGDisplay::main().hide_cursor();
        // Dropping "mouse moved" events is not enough: the window server moves
        // the pointer before apps are told. This cuts the hand from the arrow;
        // events keep coming with their deltas.
        let _ = CGDisplay::associate_mouse_and_mouse_cursor_position(false);
    }

    fn unpark_pointer(&mut self) {
        let _ = CGDisplay::associate_mouse_and_mouse_cursor_position(true);
        let _ = CGDisplay::main().show_cursor();
        // Caps Lock toggles in the keyboard driver, below any event tap, so
        // using it on the other machine also flipped it here. Put it back.
        if let Some(on) = self.caps_before.take() {
            caps_lock(Some(on));
        }
    }

    fn is_down(&self, key: Usage) -> bool {
        const HID_SYSTEM_STATE: i32 = 1;
        to_mac(key).is_some_and(|code| unsafe { CGEventSourceKeyState(HID_SYSTEM_STATE, code) })
    }
}

/// Read Caps Lock, or set it when given a value.
fn caps_lock(set: Option<bool>) -> Option<bool> {
    const CAPS: i32 = 1;
    const PARAM_CONNECT: u32 = 1;
    unsafe {
        let service = IOServiceGetMatchingService(0, IOServiceMatching(c"IOHIDSystem".as_ptr()));
        if service == 0 {
            return None;
        }
        let mut connection = 0;
        let opened = IOServiceOpen(service, mach_task_self_, PARAM_CONNECT, &mut connection);
        IOObjectRelease(service);
        if opened != 0 {
            return None;
        }
        let mut state = false;
        let result = match set {
            Some(on) => {
                state = on;
                IOHIDSetModifierLockState(connection, CAPS, on)
            }
            None => IOHIDGetModifierLockState(connection, CAPS, &mut state),
        };
        IOServiceClose(connection);
        (result == 0).then_some(state)
    }
}

// ---- capture ----

/// Bits in the event flags that say which *side's* modifier is down. The
/// public flags only say "some Shift", which cannot tell a release of left
/// Shift from right Shift still being held.
fn modifier_bit(key: Usage) -> Option<u64> {
    Some(match key {
        L_CTRL => 0x1,
        L_SHIFT => 0x2,
        R_SHIFT => 0x4,
        L_GUI => 0x8,
        R_GUI => 0x10,
        L_ALT => 0x20,
        R_ALT => 0x40,
        R_CTRL => 0x2000,
        _ => return None,
    })
}

/// The marks that macOS puts on a key for being the key it is.
fn marks(key: Usage) -> CGEventFlags {
    const FN: CGEventFlags = CGEventFlags::CGEventFlagSecondaryFn;
    const PAD: CGEventFlags = CGEventFlags::CGEventFlagNumericPad;
    match key {
        0x4F..=0x52 => FN | PAD,         // arrows
        0x3A..=0x45 | 0x68..=0x6E => FN, // F1..F19
        0x49..=0x4E | NUM_LOCK => FN,    // Insert to Page Down, Clear
        0x54..=0x63 | 0x67 => PAD,       // the rest of the keypad
        _ => CGEventFlags::empty(),
    }
}

static TAP: AtomicPtr<c_void> = AtomicPtr::new(null_mut());

/// Ends this process, now, and starts the app again.
///
/// When the permission is taken away, macOS still asks our tap about every
/// event but no longer accepts the answer. Keyboard and mouse stand still, for
/// the whole Mac, and each time the tap is turned on again. Ending the process is
/// the one thing sure to stop that. Nothing needs cleaning up first: the other
/// computer sees the connection end, and macOS frees the pointer.
fn start_over(why: &str) -> ! {
    log::warn!("{why}; starting again");
    open_again();
    unsafe { _exit(1) }
}

/// Opens this app once more, a moment later, when this copy of it has ended.
pub fn open_again() {
    let app = std::env::current_exe().ok().and_then(|exe| exe.ancestors().nth(3).map(|p| p.to_owned()));
    if let Some(app) = app.filter(|p| p.extension().is_some_and(|e| e == "app")) {
        let _ =
            std::process::Command::new("/bin/sh").args(["-c", "sleep 1; exec /usr/bin/open \"$0\""]).arg(app).spawn();
    }
}

/// macOS tells everyone when somebody changes who may control the computer. It
/// can take a moment until asking gives the new answer.
extern "C" fn permissions_changed(_: *mut c_void, _: *mut c_void, _: CFStringRef, _: *const c_void, _: *const c_void) {
    std::thread::spawn(|| {
        for wait in [0, 100, 200, 400, 800, 1500] {
            std::thread::sleep(Duration::from_millis(wait));
            if !TAP.load(Ordering::Acquire).is_null() && !allowed() {
                start_over(TAKEN);
            }
        }
    });
}

const TAKEN: &str = "macOS took away the permission to use the keyboard and mouse";

/// Watches all input until the process ends. Must own its thread.
pub fn capture(router: Arc<Mutex<Router>>, ready: impl FnOnce()) -> Result<()> {
    use CGEventType::*;
    static WATCH: Once = Once::new();
    WATCH.call_once(|| unsafe {
        let name = CFString::from_static_string("com.apple.accessibility.api");
        const AT_ONCE: isize = 4;
        CFNotificationCenterAddObserver(
            CFNotificationCenterGetDistributedCenter(),
            permissions_changed as *const c_void,
            permissions_changed,
            name.as_concrete_TypeRef(),
            std::ptr::null(),
            AT_ONCE,
        );
    });
    let paused = Mutex::new(None::<Instant>);
    let tap = CGEventTap::new(
        CGEventTapLocation::Session,
        CGEventTapPlacement::HeadInsertEventTap,
        CGEventTapOptions::Default, // "Default" may drop events; "ListenOnly" may not
        vec![
            KeyDown,
            KeyUp,
            FlagsChanged,
            MouseMoved,
            LeftMouseDown,
            LeftMouseUp,
            LeftMouseDragged,
            RightMouseDown,
            RightMouseUp,
            RightMouseDragged,
            OtherMouseDown,
            OtherMouseUp,
            OtherMouseDragged,
            ScrollWheel,
        ],
        move |_, kind, event| {
            if matches!(kind, TapDisabledByTimeout | TapDisabledByUserInput) {
                // macOS turns off a tap it finds too slow. Not re-enabling it
                // would leave the hotkey dead without any visible error, but
                // insisting could lock the person out.
                let before = paused.lock().unwrap().replace(Instant::now());
                if !allowed() {
                    start_over(TAKEN);
                }
                if before.is_some_and(|t| t.elapsed() < Duration::from_secs(60)) {
                    start_over("macOS paused input capture twice in a minute");
                }
                log::warn!("macOS paused input capture; resuming");
                unsafe { CGEventTapEnable(TAP.load(Ordering::Acquire).cast(), true) };
                return CallbackResult::Keep;
            }
            if event.get_integer_value_field(EventField::EVENT_SOURCE_USER_DATA) == MAGIC {
                return CallbackResult::Keep;
            }
            match handle(&mut router.lock().unwrap(), kind, event) {
                Verdict::Pass => CallbackResult::Keep,
                Verdict::Swallow => CallbackResult::Drop,
            }
        },
    )
    .ok()
    .context("macOS refused to create the event tap; check the Accessibility permission")?;

    TAP.store(tap.mach_port().as_concrete_TypeRef().cast(), Ordering::Release);
    let source = tap.mach_port().create_runloop_source(0).ok().context("could not watch the event tap")?;
    CFRunLoop::get_current().add_source(&source, unsafe { kCFRunLoopCommonModes });
    tap.enable();
    ready();
    // Looking every minute also finds a change that nobody told us about.
    loop {
        let ended = CFRunLoop::run_in_mode(unsafe { kCFRunLoopDefaultMode }, Duration::from_secs(60), false);
        if !allowed() {
            start_over(TAKEN);
        }
        if ended == CFRunLoopRunResult::Finished {
            TAP.store(null_mut(), Ordering::Release);
            bail!("macOS ended input capture"); // the caller tries again
        }
    }
}

fn handle(router: &mut Router, kind: CGEventType, event: &CGEvent) -> Verdict {
    use CGEventType::*;
    let int = |field| event.get_integer_value_field(field);
    let real = |field| event.get_double_value_field(field);
    match kind {
        KeyDown | KeyUp | FlagsChanged => {
            let Some(key) = from_mac(int(EventField::KEYBOARD_EVENT_KEYCODE) as u16) else {
                // For example the fn/globe key, which has no PC equivalent.
                return if router.is_controlling() { Verdict::Swallow } else { Verdict::Pass };
            };
            if key == CAPS_LOCK {
                // macOS reports one event per toggle, never a release.
                let v = router.on_key(key, true);
                router.on_key(key, false);
                return v;
            }
            let down = match (kind, modifier_bit(key)) {
                (FlagsChanged, Some(bit)) => event.get_flags().bits() & bit != 0,
                (FlagsChanged, None) => return Verdict::Pass,
                _ => matches!(kind, KeyDown),
            };
            // A held key repeats with a mark. A press without it is a new one, so if the
            // key still seems held, its release was hidden from us. `is_down` cannot tell:
            // macOS already counts this press.
            if matches!(kind, KeyDown) && int(EventField::KEYBOARD_EVENT_AUTOREPEAT) == 0 {
                router.on_key(key, false);
            }
            router.on_key(key, down)
        }
        LeftMouseDown => router.on_button(0, true),
        LeftMouseUp => router.on_button(0, false),
        RightMouseDown => router.on_button(1, true),
        RightMouseUp => router.on_button(1, false),
        OtherMouseDown | OtherMouseUp => {
            router.on_button(int(EventField::MOUSE_EVENT_BUTTON_NUMBER) as u8, matches!(kind, OtherMouseDown))
        }
        MouseMoved | LeftMouseDragged | RightMouseDragged | OtherMouseDragged => {
            router.on_motion(real(EventField::MOUSE_EVENT_DELTA_X) as f32, real(EventField::MOUSE_EVENT_DELTA_Y) as f32)
        }
        ScrollWheel => {
            let (x, y) = if int(EventField::SCROLL_WHEEL_EVENT_IS_CONTINUOUS) != 0 {
                (
                    real(EventField::SCROLL_WHEEL_EVENT_POINT_DELTA_AXIS_2) * WHEEL_PER_POINT,
                    real(EventField::SCROLL_WHEEL_EVENT_POINT_DELTA_AXIS_1) * WHEEL_PER_POINT,
                )
            } else {
                // A clicky wheel: one event per notch.
                let notch = |field| int(field).signum() as f64 * 120.0;
                (notch(EventField::SCROLL_WHEEL_EVENT_DELTA_AXIS_2), notch(EventField::SCROLL_WHEEL_EVENT_DELTA_AXIS_1))
            };
            // macOS counts left as positive, the wire (like Windows) right.
            router.on_scroll(-x as f32, y as f32)
        }
        _ => Verdict::Pass,
    }
}

// ---- injection ----

pub struct Input {
    source: CGEventSource,
    held: KeySet,
    buttons: u8,
    /// Where we last put the pointer, and when. Asking macOS right after
    /// posting a move can return the position from before it.
    pointer: Option<(CGPoint, Instant)>,
    scroll_rest: (f64, f64),
    last_click: Option<(u8, CGPoint, Instant)>,
    clicks: i64,
}

impl Input {
    pub fn new() -> Result<Self> {
        let source = CGEventSource::new(CGEventSourceStateID::HIDSystemState).ok().context("no event source")?;
        // By default macOS ignores the real keyboard and trackpad for 0.25 s
        // after each injected event. Both should work at once.
        unsafe {
            use foreign_types::ForeignType;
            CGEventSourceSetLocalEventsSuppressionInterval(source.as_ptr().cast(), 0.0);
        }
        Ok(Input {
            source,
            held: KeySet::default(),
            buttons: 0,
            pointer: None,
            scroll_rest: (0.0, 0.0),
            last_click: None,
            clicks: 0,
        })
    }

    fn position(&self) -> CGPoint {
        match self.pointer {
            Some((p, at)) if at.elapsed() < Duration::from_millis(50) => p,
            _ => CGEvent::new(self.source.clone()).map_or(CGPoint::new(0.0, 0.0), |e| e.location()),
        }
    }

    /// Modifier flags are not derived by macOS from the keys we press; every
    /// event must state them, or Cmd+C arrives as a plain C.
    fn flags(&self) -> CGEventFlags {
        let mut flags = CGEventFlags::empty();
        for key in self.held.iter() {
            flags |= match key {
                L_CTRL | R_CTRL => CGEventFlags::CGEventFlagControl,
                L_SHIFT | R_SHIFT => CGEventFlags::CGEventFlagShift,
                L_ALT | R_ALT => CGEventFlags::CGEventFlagAlternate,
                L_GUI | R_GUI => CGEventFlags::CGEventFlagCommand,
                _ => continue,
            };
            flags |= CGEventFlags::from_bits_retain(modifier_bit(key).unwrap_or(0));
        }
        if caps_lock(None) == Some(true) {
            flags |= CGEventFlags::CGEventFlagAlphaShift;
        }
        flags
    }

    fn post(&self, event: Result<CGEvent, ()>, adjust: impl FnOnce(&CGEvent)) {
        let Ok(event) = event else {
            log::warn!("macOS could not create an input event");
            return;
        };
        adjust(&event);
        event.set_integer_value_field(EventField::EVENT_SOURCE_USER_DATA, MAGIC);
        event.post(CGEventTapLocation::HID);
    }

    fn post_mouse(&self, kind: CGEventType, at: CGPoint, button: u8, adjust: impl FnOnce(&CGEvent)) {
        let which = match button {
            0 => CGMouseButton::Left,
            1 => CGMouseButton::Right,
            _ => CGMouseButton::Center,
        };
        self.post(CGEvent::new_mouse_event(self.source.clone(), kind, at, which), |e| {
            if button > 2 {
                e.set_integer_value_field(EventField::MOUSE_EVENT_BUTTON_NUMBER, button as i64);
            }
            e.set_flags(self.flags());
            adjust(e);
        });
    }
}

impl Injector for Input {
    fn key(&mut self, key: Usage, down: bool, repeat: bool) {
        if key == CAPS_LOCK {
            // Posting the key does not change the lock; the driver must be told.
            if down && let Some(on) = caps_lock(None) {
                caps_lock(Some(!on));
            }
            return;
        }
        let Some(code) = to_mac(key) else { return };
        if down {
            self.held.insert(key);
        } else {
            self.held.remove(key);
        }
        let flags = self.flags();
        self.post(CGEvent::new_keyboard_event(self.source.clone(), code, down), |e| {
            if is_modifier(key) {
                e.set_type(CGEventType::FlagsChanged);
                e.set_flags(flags);
            } else {
                // Not the flags that the new event comes with. Those are what the
                // key before it left behind, and an F with the mark of an arrow
                // is the shortcut for full screen.
                e.set_flags(marks(key) | flags);
                e.set_integer_value_field(EventField::KEYBOARD_EVENT_AUTOREPEAT, repeat as i64);
            }
        });
    }

    fn button(&mut self, button: u8, down: bool) {
        use CGEventType::*;
        let at = self.position();
        if down {
            self.buttons |= 1 << button;
            // Apps do not detect double clicks themselves; the event carries a count.
            let again = self.last_click.is_some_and(|(b, p, t)| {
                b == button && t.elapsed() < Duration::from_millis(500) && (p.x - at.x).abs() + (p.y - at.y).abs() < 6.0
            });
            self.clicks = if again { self.clicks + 1 } else { 1 };
            self.last_click = Some((button, at, Instant::now()));
        } else {
            self.buttons &= !(1 << button);
        }
        let kind = match (button, down) {
            (0, true) => LeftMouseDown,
            (0, false) => LeftMouseUp,
            (1, true) => RightMouseDown,
            (1, false) => RightMouseUp,
            (_, true) => OtherMouseDown,
            (_, false) => OtherMouseUp,
        };
        let clicks = self.clicks;
        self.post_mouse(kind, at, button, |e| e.set_integer_value_field(EventField::MOUSE_EVENT_CLICK_STATE, clicks));
    }

    fn motion(&mut self, dx: f64, dy: f64) {
        use CGEventType::*;
        let from = self.position();
        let (x, y) = clamp_to_screens(&screens(), (from.x + dx, from.y + dy));
        let to = CGPoint::new(x, y);
        self.pointer = Some((to, Instant::now()));
        // While a button is held macOS expects "dragged", not "moved".
        let (kind, button) = match self.buttons {
            0 => (MouseMoved, 0),
            b if b & 1 != 0 => (LeftMouseDragged, 0),
            b if b & 2 != 0 => (RightMouseDragged, 1),
            b => (OtherMouseDragged, b.trailing_zeros() as u8),
        };
        self.post_mouse(kind, to, button, |e| {
            // Games and 3D apps read the deltas rather than the position.
            e.set_double_value_field(EventField::MOUSE_EVENT_DELTA_X, dx);
            e.set_double_value_field(EventField::MOUSE_EVENT_DELTA_Y, dy);
        });
    }

    fn scroll(&mut self, dx: f64, dy: f64) {
        // Events take whole points; carry the remainder so slow scrolling is not lost.
        let (x, y) = (self.scroll_rest.0 - dx / WHEEL_PER_POINT, self.scroll_rest.1 + dy / WHEEL_PER_POINT);
        self.scroll_rest = (x.fract(), y.fract());
        if x.trunc() == 0.0 && y.trunc() == 0.0 {
            return;
        }
        let event = CGEvent::new_scroll_event(self.source.clone(), ScrollEventUnit::PIXEL, 2, y as i32, x as i32, 0);
        self.post(event, |e| e.set_flags(self.flags()));
    }

    fn repeat_timing(&self) -> (Duration, Duration) {
        // Stored in units of 15 ms.
        let read = |name, default| Duration::from_millis(15 * preference(name).unwrap_or(default).clamp(1, 200) as u64);
        (read("InitialKeyRepeat", 25), read("KeyRepeat", 6))
    }
}

fn screens() -> Vec<Rect> {
    CGDisplay::active_displays()
        .unwrap_or_default()
        .into_iter()
        .map(|id| {
            let b = CGDisplay::new(id).bounds();
            Rect {
                left: b.origin.x,
                top: b.origin.y,
                right: b.origin.x + b.size.width,
                bottom: b.origin.y + b.size.height,
            }
        })
        .collect()
}

fn preference(name: &str) -> Option<i64> {
    let key = CFString::new(name);
    unsafe {
        let value = CFPreferencesCopyAppValue(key.as_concrete_TypeRef(), kCFPreferencesAnyApplication);
        if value.is_null() {
            return None;
        }
        CFType::wrap_under_create_rule(value).downcast::<CFNumber>()?.to_i64()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abrakeydabra_core::protocol::Message;
    use std::sync::mpsc::channel;
    use std::thread;

    /// macOS itself knows the marks. A source with a state of its own has no
    /// key before this one that could leave something behind.
    #[test]
    fn a_key_has_only_its_own_marks() {
        let source = CGEventSource::new(CGEventSourceStateID::Private).unwrap();
        let both = CGEventFlags::CGEventFlagNumericPad | CGEventFlags::CGEventFlagSecondaryFn;
        for key in (0..=u8::MAX).filter(|k| !is_modifier(*k) && *k != CAPS_LOCK) {
            let Some(code) = to_mac(key) else { continue };
            let event = CGEvent::new_keyboard_event(source.clone(), code, true).unwrap();
            assert_eq!(marks(key), event.get_flags() & both, "key {key:#x}");
        }
        assert_eq!(marks(0x09), CGEventFlags::empty()); // F, as in fn+F for full screen
        assert_eq!(marks(0x4F), both); // Right
    }

    unsafe extern "C" {
        fn CGEventSourceSecondsSinceLastEventType(state: i32, kind: u32) -> f64;
        fn CGEventSourceFlagsState(state: i32) -> u64;
    }

    fn wait_until_idle() {
        const ANY_INPUT: u32 = !0;
        let give_up = Instant::now() + Duration::from_secs(45);
        while unsafe { CGEventSourceSecondsSinceLastEventType(1, ANY_INPUT) } < 2.0 {
            assert!(Instant::now() < give_up, "this Mac is in use; run the test when it is idle");
            thread::sleep(Duration::from_millis(100));
        }
    }

    /// Uses the real macOS input system for about a second, so it is opt-in:
    /// `cargo test -p abrakeydabra -- --ignored`. It presses only F13-F20 and
    /// nudges the pointer, so it cannot type into whatever app is open. While it
    /// runs, real key presses are captured too, so it first waits for a pause.
    #[test]
    #[ignore = "injects real input; needs Accessibility permission"]
    fn real_event_tap_and_injection() {
        prepare().unwrap();
        assert_eq!(missing_permission(), None, "asking a tap made for this");
        wait_until_idle();
        let hotkey = Hotkey::parse("ctrl+alt+f19").unwrap();
        let router = Arc::new(Mutex::new(Router::new(Box::new(Local::default()), hotkey)));
        let (tx, rx) = channel();
        router.lock().unwrap().connected(tx);
        let r = router.clone();
        thread::spawn(move || capture(r, || {}).unwrap());
        let settle = || thread::sleep(Duration::from_millis(150));
        settle();
        assert_eq!(missing_permission(), None, "asking the running tap");

        // Events without our mark look like a physical keyboard to the tap.
        let source = CGEventSource::new(CGEventSourceStateID::HIDSystemState).unwrap();
        let post = |key: Usage, down: bool, flags: u64, repeat: bool| {
            let e = CGEvent::new_keyboard_event(source.clone(), to_mac(key).unwrap(), down).unwrap();
            if is_modifier(key) {
                e.set_type(CGEventType::FlagsChanged);
            }
            e.set_flags(CGEventFlags::from_bits_retain(flags));
            e.set_integer_value_field(EventField::KEYBOARD_EVENT_AUTOREPEAT, repeat as i64);
            e.post(CGEventTapLocation::HID);
        };
        let press = |key, down, flags| post(key, down, flags, false);
        let hotkey_press = || {
            let (ctrl, alt) = (0x40001, 0x80020);
            press(L_CTRL, true, ctrl);
            press(L_ALT, true, ctrl | alt);
            press(0x6E, true, ctrl | alt);
            settle(); // like a person: macOS says which keys are held now, not at the press
            press(0x6E, false, ctrl | alt);
            press(L_ALT, false, ctrl);
            press(L_CTRL, false, 0);
            settle();
        };
        let position = || CGEvent::new(source.clone()).unwrap().location();

        // Modifiers added to a key that is already held are no hotkey.
        let (ctrl, alt) = (0x40001, 0x80020);
        press(0x6E, true, 0);
        press(L_CTRL, true, ctrl);
        press(L_ALT, true, ctrl | alt);
        post(0x6E, true, ctrl | alt, true);
        settle();
        assert!(!router.lock().unwrap().is_controlling(), "a held key switched");
        press(L_ALT, false, ctrl);
        press(L_CTRL, false, 0);

        // Our own mark hides this release from the tap, like a password field would.
        // The hotkey must work all the same.
        let mut input = Input::new().unwrap();
        input.key(0x6E, false, false);
        settle();
        hotkey_press();
        assert!(router.lock().unwrap().is_controlling(), "hotkey was not seen");
        assert_eq!(rx.try_iter().next(), Some(Message::Enter));

        // Captured keys and scrolling reach the queue.
        press(0x6D, true, 0); // F18
        press(0x6D, false, 0);
        CGEvent::new_scroll_event(source.clone(), ScrollEventUnit::PIXEL, 2, 5, 2, 0)
            .unwrap()
            .post(CGEventTapLocation::HID);
        settle();
        // Someone may still touch the keyboard, so look only for our own input.
        let has = |m: &Message, key| matches!(m, Message::Keys(keys) if keys.contains(&key));
        let seen: Vec<_> = rx.try_iter().collect();
        assert!(seen.iter().any(|m| has(m, 0x6D)), "key press not captured: {seen:?}");
        assert!(!has(seen.iter().rfind(|m| matches!(m, Message::Keys(_))).unwrap(), 0x6D), "release not captured");
        assert!(seen.contains(&Message::Scroll { dx: -6.0, dy: 15.0 }), "scroll not captured: {seen:?}");

        // Our own injected events pass through untouched instead of echoing.
        input.key(0x6C, true, false); // F17
        input.key(0x6C, false, false);
        settle();
        assert!(!rx.try_iter().any(|m| has(&m, 0x6C)), "injected key was captured again");

        // F17 has the fn mark and A has not, so A must clear it. Only its
        // release, which types nothing.
        let fn_is_left = || unsafe { CGEventSourceFlagsState(1) } & CGEventFlags::CGEventFlagSecondaryFn.bits() != 0;
        assert!(fn_is_left(), "F17 came without its mark");
        input.key(0x04, false, false);
        settle();
        assert!(!fn_is_left(), "a key took the mark of the key before it");

        hotkey_press();
        assert!(!router.lock().unwrap().is_controlling());

        // Injected movement really moves the pointer. Then put it back.
        let before = position();
        let dx = if before.x > 100.0 { -40.0 } else { 40.0 };
        input.motion(dx, 0.0);
        settle();
        let moved = position().x - before.x;
        input.motion(-dx, 0.0);
        assert!((moved - dx).abs() < 3.0, "asked for {dx}, moved {moved}");

        // Caps Lock can be read and written (writes the value it already has).
        let caps = caps_lock(None).expect("cannot read Caps Lock");
        assert_eq!(caps_lock(Some(caps)), Some(caps));
        let (delay, every) = input.repeat_timing();
        println!("key repeat from system settings: {delay:?} then {every:?}");
    }
}
