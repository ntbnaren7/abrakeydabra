//! The window on macOS, dialogs, login item and opening files.

use anyhow::{Result, bail};
use block2::RcBlock;
use objc2::{MainThreadMarker, Message};
use objc2_app_kit::{
    NSAlert, NSAnimatablePropertyContainer, NSAnimationContext, NSApplication, NSScreen, NSWindow,
    NSWindowCollectionBehavior, NSWorkspace,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use objc2_quartz_core::{CAMediaTimingFunction, kCAMediaTimingFunctionEaseOut};
use objc2_service_management::{SMAppService, SMAppServiceStatus};
use std::cell::Cell;
use std::path::Path;
use std::process::Command;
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
    // Open over whatever is in front, full screen apps included.
    native(window).setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Transient
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
}

/// Seconds. `RESIZE` is also how long the page takes, see `--size` in panel.css.
const FADE: f64 = 0.15;
const RESIZE: f64 = 0.26;

thread_local! {
    /// Goes up with each showing and hiding, so that a fade that was overtaken
    /// by the next one does not still hide the window at its end.
    static TURN: Cell<u64> = const { Cell::new(0) };
}

fn next_turn() -> u64 {
    TURN.set(TURN.get() + 1);
    TURN.get()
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
pub fn place(window: &Window, (x, y, w, h): (f64, f64, f64, f64), gently: bool) {
    let Some(main) = MainThreadMarker::new() else { return };
    let Some(screen) = NSScreen::screens(main).firstObject() else { return };
    let frame = NSRect::new(NSPoint::new(x, screen.frame().size.height - y - h), NSSize::new(w, h));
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
    next_turn();
    if !window.isVisible() {
        window.setAlphaValue(0.0);
    }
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
    let (window, turn) = (native(window).retain(), next_turn());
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

pub fn click_through(window: &Window, on: bool) {
    native(window).setIgnoresMouseEvents(on);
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

pub fn open_permissions() {
    let _ = Command::new("open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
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
