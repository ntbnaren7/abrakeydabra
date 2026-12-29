//! The window on macOS, dialogs, login item and opening files.

use abrakeydabra::{icon, platform};
use anyhow::{Result, bail};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::{AnyThread, MainThreadMarker, Message};
use objc2_app_kit::{
    NSAlert, NSAnimatablePropertyContainer, NSAnimationContext, NSApplication, NSBackingStoreType, NSBitmapImageRep,
    NSColor, NSDeviceRGBColorSpace, NSEvent, NSFont, NSFontWeightSemibold, NSImage, NSImageView, NSScreen,
    NSStatusWindowLevel, NSTextField, NSWindow, NSWindowCollectionBehavior, NSWindowStyleMask, NSWorkspace,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use objc2_quartz_core::{CAMediaTimingFunction, kCAMediaTimingFunctionEaseOut};
use objc2_service_management::{SMAppService, SMAppServiceStatus};
use std::cell::Cell;
use std::path::Path;
use std::process::Command;
use std::thread::LocalKey;
use std::time::Instant;
use tao::event_loop::EventLoop;
use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS, WindowExtMacOS};
use tao::window::{Window, WindowBuilder};
use tray_icon::{Icon, TrayIcon};
use window_vibrancy::{NSVisualEffectMaterial, NSVisualEffectState, apply_vibrancy};
use wry::WebViewBuilder;

pub fn before_anything() {}

/// "Accessory" means a menu bar icon only: no Dock icon, no app menu.
pub fn setup<T>(events: &mut EventLoop<T>) {
    events.set_activation_policy(ActivationPolicy::Accessory);
}

/// A "template" is recolored by macOS to suit a light or dark menu bar.
pub fn set_icon(tray: &TrayIcon, image: Icon, template: bool) {
    let _ = if template { tray.set_icon_templated(Some(image)) } else { tray.set_icon(Some(image)) };
}

pub fn style(window: WindowBuilder) -> WindowBuilder {
    window.with_transparent(true)
}

pub fn style_web(web: WebViewBuilder<'_>) -> WebViewBuilder<'_> {
    web.with_transparent(true)
}

fn native(window: &Window) -> &NSWindow {
    unsafe { &*window.ns_window().cast::<NSWindow>() }
}

/// The blur of the desktop behind a window is the system's to draw. A web page
/// can only blur what is inside it.
pub fn finish(window: &Window) {
    let (material, state) = (NSVisualEffectMaterial::Popover, NSVisualEffectState::Active);
    if let Err(e) = apply_vibrancy(window, material, Some(state), Some(14.0)) {
        log::warn!("no blur: {e}");
    }
    native(window).setCollectionBehavior(everywhere());
}

/// Open over whatever is in front, full screen apps included.
fn everywhere() -> NSWindowCollectionBehavior {
    NSWindowCollectionBehavior::CanJoinAllSpaces
        | NSWindowCollectionBehavior::FullScreenAuxiliary
        | NSWindowCollectionBehavior::Transient
        | NSWindowCollectionBehavior::IgnoresCycle
}

/// Seconds. `RESIZE` is also how long the page takes, see `--size` in panel.css.
const FADE: f64 = 0.15;
const RESIZE: f64 = 0.26;

thread_local! {
    /// Goes up with each showing and hiding, so that a fade that was overtaken
    /// by the next one does not still hide the window at its end.
    static TURN: Cell<u64> = const { Cell::new(0) };
    static NOTE_TURN: Cell<u64> = const { Cell::new(0) };
    static SHOWN: Cell<Option<Instant>> = const { Cell::new(None) };
}

fn next_turn(of: &'static LocalKey<Cell<u64>>) -> u64 {
    of.set(of.get() + 1);
    of.get()
}

/// Lets the system move what `change` sets through `window.animator()`.
fn animate(seconds: f64, change: impl Fn() + 'static, then: impl Fn() + 'static) {
    let calm = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
    let change = RcBlock::new(move |context: std::ptr::NonNull<NSAnimationContext>| {
        let context = unsafe { context.as_ref() };
        context.setDuration(if calm { 0.0 } else { seconds });
        let ease_out = CAMediaTimingFunction::functionWithName(unsafe { kCAMediaTimingFunctionEaseOut });
        context.setTimingFunction(Some(&ease_out));
        change();
    });
    NSAnimationContext::runAnimationGroup_completionHandler(&change, Some(&RcBlock::new(then)));
}

/// `y` counts down from the top of the main screen. macOS counts up from its bottom.
fn frame(main: MainThreadMarker, (x, y, w, h): (f64, f64, f64, f64)) -> Option<NSRect> {
    let screen = NSScreen::screens(main).firstObject()?;
    Some(NSRect::new(NSPoint::new(x, screen.frame().size.height - y - h), NSSize::new(w, h)))
}

pub fn place(window: &Window, at: (f64, f64, f64, f64), gently: bool) {
    let Some(frame) = MainThreadMarker::new().and_then(|main| frame(main, at)) else { return };
    let window = native(window).retain();
    let done = window.clone();
    if !gently {
        window.setFrame_display(frame, true);
    }
    // Also without a movement, because this ends one that may be going on.
    animate(
        if gently { RESIZE } else { 0.0 },
        move || window.animator().setFrame_display(frame, true),
        move || done.invalidateShadow(), // it follows the shape
    );
}

/// Without `focus` the window appears, but typing still goes where it went.
pub fn show(window: &Window, focus: bool) {
    let Some(main) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(main);
    app.unhideWithoutActivation();
    let window = native(window).retain();
    SHOWN.set(Some(Instant::now()));
    next_turn(&TURN);
    if !window.isVisible() {
        window.setAlphaValue(0.0);
    }
    window.setIgnoresMouseEvents(false);
    if focus {
        #[allow(deprecated)] // the replacement needs macOS 14
        app.activateIgnoringOtherApps(true);
        window.makeKeyAndOrderFront(None);
    } else {
        window.orderFrontRegardless();
    }
    animate(FADE, move || window.animator().setAlphaValue(1.0), || {});
}

pub fn hide(window: &Window) {
    let Some(main) = MainThreadMarker::new() else { return };
    let (window, turn) = (native(window).retain(), next_turn(&TURN));
    window.setIgnoresMouseEvents(true); // it is as good as gone
    let fading = window.clone();
    animate(
        FADE,
        move || fading.animator().setAlphaValue(0.0),
        move || {
            if TURN.get() != turn {
                return; // opened again in the meantime
            }
            window.orderOut(None);
            let app = NSApplication::sharedApplication(main);
            if app.isActive() && app.modalWindow().is_none() {
                app.hide(None); // gives the keyboard back to the app used before
            }
        },
    );
}

pub fn in_front(window: &Window) -> bool {
    native(window).isKeyWindow()
}

/// Was there a click just now, outside this window? Only a click after it
/// appeared counts, or the one on the icon would close what it opened.
pub fn clicked_elsewhere(window: &Window) -> bool {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceSecondsSinceLastEventType(state: i32, kind: u32) -> f64;
    }
    const SESSION: i32 = 0;
    const LEFT_DOWN: u32 = 1;
    let (at, frame) = (NSEvent::mouseLocation(), native(window).frame());
    let (x, y) = (at.x - frame.origin.x, at.y - frame.origin.y);
    let inside = x >= 0.0 && y >= 0.0 && x < frame.size.width && y < frame.size.height;
    let shown = SHOWN.get().map_or(0.0, |t| t.elapsed().as_secs_f64());
    !inside && unsafe { CGEventSourceSecondsSinceLastEventType(SESSION, LEFT_DOWN) } < shown.min(0.2)
}

/// The small window that says who is in control.
pub struct Note(Option<Parts>);

struct Parts {
    window: Retained<NSWindow>,
    picture: Retained<NSImageView>,
    words: Retained<NSTextField>,
}

impl Note {
    pub fn new() -> Self {
        Note(MainThreadMarker::new().map(|main| {
            let window = unsafe {
                NSWindow::initWithContentRect_styleMask_backing_defer(
                    main.alloc(),
                    NSRect::ZERO,
                    NSWindowStyleMask::Borderless,
                    NSBackingStoreType::Buffered,
                    true,
                )
            };
            unsafe { window.setReleasedWhenClosed(false) }; // it is ours
            window.setOpaque(false);
            window.setBackgroundColor(Some(&NSColor::clearColor()));
            window.setHasShadow(true);
            window.setIgnoresMouseEvents(true); // never in the way
            window.setLevel(NSStatusWindowLevel);
            window.setCollectionBehavior(everywhere());
            window.setAlphaValue(0.0);
            let picture = NSImageView::new(main);
            let words = NSTextField::labelWithString(&NSString::new(), main);
            words.setFont(Some(&NSFont::systemFontOfSize_weight(13.0, unsafe { NSFontWeightSemibold })));
            picture.addSubview(&words);
            window.setContentView(Some(&picture));
            Parts { window, picture, words }
        }))
    }

    /// `place` turns a size into a corner of the screen and its scale.
    pub fn show(&self, mac: bool, words: &str, place: impl FnOnce((f64, f64)) -> Option<((f64, f64), f64)>) {
        let (Some(parts), Some(main)) = (&self.0, MainThreadMarker::new()) else { return };
        parts.words.setStringValue(&NSString::from_str(words));
        let color =
            if mac { NSColor::colorWithSRGBRed_green_blue_alpha(0.08, 0.09, 0.11, 1.0) } else { NSColor::whiteColor() };
        parts.words.setTextColor(Some(&color));
        let text = parts.words.fittingSize();
        let (before, after, height) = icon::NOTE;
        let width = (before + text.width.min(420.0) + after).ceil();
        let Some(((x, y), scale)) = place((width, height)) else { return };
        let Some(frame) = frame(main, (x, y, width, height)) else { return };

        parts.words.setFrame(NSRect::new(NSPoint::new(before, ((height - text.height) / 2.0).round()), text));
        parts.picture.setImage(picture(&icon::note(width, scale, 14.0, mac), (width, height), scale).as_deref());
        let window = parts.window.clone();
        next_turn(&NOTE_TURN);
        window.setFrame_display(frame, true);
        window.orderFrontRegardless();
        window.invalidateShadow(); // it follows the shape
        animate(FADE, move || window.animator().setAlphaValue(1.0), || {});
    }

    pub fn hide(&self) {
        let Some(parts) = &self.0 else { return };
        let (window, turn) = (parts.window.clone(), next_turn(&NOTE_TURN));
        let fading = window.clone();
        animate(
            FADE,
            move || fading.animator().setAlphaValue(0.0),
            move || {
                if NOTE_TURN.get() == turn {
                    window.orderOut(None);
                }
            },
        );
    }
}

fn picture(rgba: &[u8], (width, height): (f64, f64), scale: f64) -> Option<Retained<NSImage>> {
    let (w, h) = ((width * scale).round() as isize, (height * scale).round() as isize);
    let bitmap = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(), std::ptr::null_mut(), w, h, 8, 4, true, false, NSDeviceRGBColorSpace, w * 4, 32,
        )
    }?;
    // It expects colors that are already multiplied by the opacity.
    let ready: Vec<u8> = rgba
        .chunks(4)
        .flat_map(|p| [0, 1, 2, 3].map(|i| if i == 3 { p[3] } else { (p[i] as u16 * p[3] as u16 / 255) as u8 }))
        .collect();
    unsafe { std::ptr::copy_nonoverlapping(ready.as_ptr(), bitmap.bitmapData(), ready.len()) };
    let image = NSImage::initWithSize(NSImage::alloc(), NSSize::new(width, height));
    image.addRepresentation(&bitmap);
    Some(image)
}

pub fn message(title: &str, text: &str) {
    let Some(main) = MainThreadMarker::new() else { return };
    let alert = NSAlert::new(main);
    alert.setMessageText(&NSString::from_str(title));
    alert.setInformativeText(&NSString::from_str(text));
    alert.addButtonWithTitle(&NSString::from_str("OK"));
    // A menu bar app is never "in front" by itself, so its dialogs would open
    // behind other windows.
    #[allow(deprecated)] // the replacement needs macOS 14
    NSApplication::sharedApplication(main).activateIgnoringOtherApps(true);
    alert.runModal();
}

pub fn starts_at_login() -> bool {
    unsafe { SMAppService::mainAppService().status() == SMAppServiceStatus::Enabled }
}

pub fn set_start_at_login(on: bool) -> Result<()> {
    let service = unsafe { SMAppService::mainAppService() };
    let result = unsafe { if on { service.registerAndReturnError() } else { service.unregisterAndReturnError() } };
    if let Err(e) = result {
        bail!("{}. Is Abrakeydabra in your Applications folder?", e.localizedDescription());
    }
    Ok(())
}

/// Opens the list in System Settings where the first of these is missing.
pub fn open_permissions(missing: &[&str]) {
    let list = if missing.first() == Some(&platform::INPUT_MONITORING) { "ListenEvent" } else { "Accessibility" };
    let _ = Command::new("open")
        .arg(format!("x-apple.systempreferences:com.apple.preference.security?Privacy_{list}"))
        .status();
}

/// Opens a web page in the browser.
pub fn open_page(url: &str) -> Result<()> {
    if !Command::new("open").arg(url).status()?.success() {
        bail!("macOS could not open the browser");
    }
    Ok(())
}

pub fn open_text(path: &Path) -> Result<()> {
    if !Command::new("open").arg("-t").arg(path).status()?.success() {
        bail!("macOS could not open {}", path.display());
    }
    Ok(())
}
