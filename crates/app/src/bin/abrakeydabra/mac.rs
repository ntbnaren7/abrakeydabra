//! The window on macOS, dialogs, login item and opening files.

use anyhow::{Result, bail};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSAlert, NSApplication, NSWindow, NSWindowCollectionBehavior};
use objc2_foundation::NSString;
use objc2_service_management::{SMAppService, SMAppServiceStatus};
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

/// Without `focus` the window appears, but typing still goes where it went.
pub fn show(window: &Window, focus: bool) {
    let Some(main) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(main);
    app.unhideWithoutActivation();
    let window = native(window);
    if focus {
        #[allow(deprecated)] // the replacement needs macOS 14
        app.activateIgnoringOtherApps(true);
        window.makeKeyAndOrderFront(None);
    } else {
        window.orderFrontRegardless();
    }
    window.invalidateShadow(); // it follows the shape, which may have changed
}

pub fn reshaped(window: &Window) {
    native(window).invalidateShadow();
}

pub fn hide(window: &Window) {
    let Some(main) = MainThreadMarker::new() else { return };
    native(window).orderOut(None);
    let app = NSApplication::sharedApplication(main);
    if app.isActive() {
        app.hide(None); // gives the keyboard back to the app used before
    }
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

pub fn open_text(path: &Path) -> Result<()> {
    if !Command::new("open").arg("-t").arg(path).status()?.success() {
        bail!("macOS could not open {}", path.display());
    }
    Ok(())
}
