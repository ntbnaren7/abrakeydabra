//! macOS dialogs, login item and opening files.

use anyhow::{Result, bail};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSAlert, NSApplication};
use objc2_foundation::NSString;
use objc2_service_management::{SMAppService, SMAppServiceStatus};
use std::path::Path;
use std::process::Command;
use tao::event_loop::EventLoop;
use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
use tray_icon::{Icon, TrayIcon};

/// "Accessory" means a menu bar icon only: no Dock icon, no app menu.
pub fn setup<T>(events: &mut EventLoop<T>) {
    events.set_activation_policy(ActivationPolicy::Accessory);
}

/// A "template" is recolored by macOS to suit a light or dark menu bar.
pub fn set_icon(tray: &TrayIcon, image: Icon, template: bool) {
    let _ = if template { tray.set_icon_templated(Some(image)) } else { tray.set_icon(Some(image)) };
}

pub fn message(title: &str, text: &str) {
    alert(title, text, "OK");
}

pub fn show_code(address: &str, code: &str) {
    alert(
        "Pair with a Windows PC",
        &format!(
            "On the PC, click the Abrakeydabra icon, choose “Pair with a Mac…” and enter:\n\n\
             Address:  {address}\n\nCode:  {code}\n\n\
             You can close this. The code also appears in the menu and works for 10 minutes."
        ),
        "Close",
    );
}

fn alert(title: &str, text: &str, button: &str) {
    let Some(main) = MainThreadMarker::new() else { return };
    let alert = NSAlert::new(main);
    alert.setMessageText(&NSString::from_str(title));
    alert.setInformativeText(&NSString::from_str(text));
    alert.addButtonWithTitle(&NSString::from_str(button));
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
