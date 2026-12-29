//! The menu bar (macOS) and tray (Windows) front end.
#![windows_subsystem = "windows"] // no console window behind the tray icon

#[cfg_attr(target_os = "macos", path = "mac.rs")]
#[cfg_attr(windows, path = "windows.rs")]
mod desktop;
mod log_file;
mod panel;

use abrakeydabra::config::{self, Config};
use abrakeydabra::engine::{Engine, Link, OnlyCopy, Status};
use abrakeydabra::icon::{self, Look};
use abrakeydabra::vault::Owner;
use abrakeydabra::{discovery, platform, short, update};
use anyhow::Result;
use log_file::LogFile;
use panel::Panel;
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};
use tao::event::{Event as LoopEvent, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

const MAC: bool = cfg!(target_os = "macos");
const HERE: &str = if MAC { "this Mac" } else { "this PC" };
/// How long a closed panel stays loaded, so that opening it again is instant.
const KEEP: Duration = Duration::from_secs(20);
const PRIVACY: &str = "https://github.com/ntbnaren7/abrakeydabra/blob/main/PRIVACY.md";

enum UserEvent {
    /// Something in `Engine::status` may have changed.
    Engine,
    /// The panel says `[action, value]`; `ui/panel.js` lists them.
    Panel(String),
    IconClicked,
    Menu(MenuId),
    SettingsFile,
    Update(Update),
}

/// How far the search for a newer version is. The panel shows it.
#[derive(Clone, Serialize)]
#[serde(tag = "step", rename_all = "lowercase")]
enum Update {
    Idle,
    Looking,
    /// There is nothing newer.
    None,
    Found {
        version: String,
        /// Otherwise the download page opens.
        installs: bool,
    },
    Getting,
    Failed {
        why: String,
    },
    /// Installed. The app only has to start again.
    Done,
}

fn main() {
    if let Err(e) = run() {
        log::error!("{e:#}");
        desktop::message("Abrakeydabra could not start", &format!("{e:#}"));
    }
}

fn run() -> Result<()> {
    desktop::before_anything();
    let only = OnlyCopy::new();
    if only.is_ok() {
        log_to_file()?; // or it would write into the log of the other one
    }
    let mut only = Some(only);

    // macOS and Windows both insist that windows live on the main thread. This
    // loop owns it, and other threads reach it by posting events.
    let mut events = EventLoopBuilder::<UserEvent>::with_user_event().build();
    desktop::setup(&mut events);
    // For working on the panel without handing over the keyboard.
    let capture = config::testing("ABRA_CAPTURE").is_none_or(|v| v != "off");
    if capture
        && let Some(Ok(_)) = only
        && let Err(e) = platform::prepare()
    {
        log::warn!("{e:#}");
    }

    let proxy = events.create_proxy();
    let p = Mutex::new(proxy.clone());
    MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
        let _ = p.lock().unwrap().send_event(UserEvent::Menu(e.id));
    })));
    let p = Mutex::new(proxy.clone());
    TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
        // Menus open on press on a Mac and on release on Windows.
        let state = if MAC { MouseButtonState::Down } else { MouseButtonState::Up };
        if matches!(e, TrayIconEvent::Click { button: MouseButton::Left, button_state, .. } if button_state == state) {
            let _ = p.lock().unwrap().send_event(UserEvent::IconClicked);
        }
    }));
    let p = proxy.clone();
    std::thread::spawn(move || {
        let mut seen = settings_changed_at();
        loop {
            std::thread::sleep(Duration::from_secs(5));
            let now = settings_changed_at();
            if now != seen && p.send_event(UserEvent::SettingsFile).is_err() {
                return; // the app is closing
            }
            seen = now;
        }
    });
    let p = Mutex::new(proxy.clone());
    let notify = Arc::new(move || {
        let _ = p.lock().unwrap().send_event(UserEvent::Engine);
    });

    let mut app: Option<App> = None;
    events.run(move |event, target, flow| {
        let mut quit = false;
        match (event, &mut app) {
            (LoopEvent::NewEvents(StartCause::Init), _) => {
                // In here, because a dialog about a mistake needs the loop to run.
                let made = (|| {
                    let only = only.take().expect("runs once")?;
                    let engine = Engine::start(only, Owner::App, capture, notify.clone())?;
                    let mut app = App::new(engine, Panel::new(target, proxy.clone())?, proxy.clone())?;
                    // First launch: a silent new icon would be easy to miss.
                    if app.before.link == Link::Nearby {
                        app.open_panel(true);
                    }
                    anyhow::Ok(app)
                })();
                match made {
                    Ok(a) => app = Some(a),
                    Err(e) => {
                        log::error!("{e:#}");
                        desktop::message("Abrakeydabra could not start", &format!("{e:#}"));
                        quit = true;
                    }
                }
            }
            (LoopEvent::NewEvents(_), Some(a)) => a.tick(),
            // macOS: the app was opened again while running.
            (LoopEvent::Reopen { .. }, Some(a)) => a.open_panel(true),
            (LoopEvent::UserEvent(UserEvent::SettingsFile), Some(a)) => a.check_settings_file(),
            (LoopEvent::UserEvent(UserEvent::Engine), Some(a)) => a.refresh(),
            (LoopEvent::UserEvent(UserEvent::Panel(text)), Some(a)) => quit = a.panel_says(&text),
            (LoopEvent::UserEvent(UserEvent::Update(update)), Some(a)) => {
                quit = matches!(update, Update::Done);
                a.update = update;
                a.draw_panel();
                #[cfg(target_os = "macos")]
                if quit {
                    log::info!("updated; starting again");
                    platform::open_again();
                }
            }
            (LoopEvent::UserEvent(UserEvent::IconClicked), Some(a)) => a.icon_clicked(),
            (LoopEvent::UserEvent(UserEvent::Menu(id)), Some(a)) => {
                if id == *a.open.id() {
                    a.open_panel(true);
                }
                quit = id == *a.quit.id();
            }
            (LoopEvent::WindowEvent { event: WindowEvent::ThemeChanged(_), .. }, Some(a)) => a.draw_panel(),
            (LoopEvent::WindowEvent { event: WindowEvent::CloseRequested, .. }, Some(a)) => a.close_panel(),
            _ => {}
        }
        if quit {
            if let Some(a) = &app {
                a.engine.stop();
                // Let the goodbye reach the other computer.
                std::thread::sleep(Duration::from_millis(100));
            }
            *flow = ControlFlow::Exit;
        } else {
            *flow = app.as_ref().and_then(App::next_tick).map_or(ControlFlow::Wait, ControlFlow::WaitUntil);
        }
    })
}

fn log_to_file() -> Result<()> {
    std::fs::create_dir_all(config::dir()?)?;
    let file = LogFile::open(config::log_file()?)?;
    // The usual `RUST_LOG` could make libraries write down more than we want.
    let level = config::testing("ABRA_LOG").and_then(|l| l.into_string().ok()).unwrap_or("info".into());
    env_logger::Builder::new()
        .parse_filters(&level)
        .format_target(false)
        .target(env_logger::Target::Pipe(Box::new(file)))
        .init();
    std::panic::set_hook(Box::new(|info| log::error!("crashed: {info}")));
    log::info!("started, version {}", env!("CARGO_PKG_VERSION"));
    Ok(())
}

struct App {
    engine: Engine,
    config: Config,
    settings_seen: Option<SystemTime>,
    tray: TrayIcon,
    open: MenuItem,
    quit: MenuItem,
    look: Option<Look>,
    panel: Panel,
    events: EventLoopProxy<UserEvent>,
    update: Update,
    /// The page has loaded.
    ready: bool,
    before: Status,
    /// Switched at least once since pairing, so no more hints.
    used: bool,
    login: bool,
    address: String,
    /// The panel will open once its page has loaded, with the focus or without.
    opening: Option<bool>,
    /// When the panel goes away by itself.
    close_at: Option<Instant>,
    hide_note_at: Option<Instant>,
    /// When to give back the memory that a closed panel takes.
    unload_at: Option<Instant>,
}

impl App {
    fn new(engine: Engine, panel: Panel, events: EventLoopProxy<UserEvent>) -> Result<Self> {
        // The right mouse button. Everything else is in the panel.
        let open = MenuItem::new("Open Abrakeydabra", true, None);
        let quit = MenuItem::new("Quit", true, None);
        let menu = Menu::with_items(&[&open, &quit])?;
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip("Abrakeydabra")
            .build()?;
        let before = engine.status();
        let config = Config::load()?;
        let mut app = App {
            engine,
            config,
            settings_seen: settings_changed_at(),
            tray,
            open,
            quit,
            look: None,
            panel,
            events,
            update: Update::Idle,
            ready: false,
            before,
            used: false,
            login: false,
            address: String::new(),
            opening: None,
            close_at: None,
            hide_note_at: None,
            unload_at: None,
        };
        app.draw_icon();
        Ok(app)
    }

    /// The engine changed: react to what is new, then draw.
    fn refresh(&mut self) {
        let now = self.engine.status();
        let before = std::mem::replace(&mut self.before, now.clone());
        if pairing(&before) && !pairing(&now) {
            self.reload(); // it may have saved an address
            self.used = false;
        }
        if now.controlling || now.controlled {
            self.used = true;
        }
        self.draw_icon();
        self.draw_panel();

        let question = |s: &Status| matches!(s.link, Link::Asked | Link::Confirm);
        if question(&now) && !question(&before) {
            // Without the focus, so that nothing being typed answers it.
            self.close_at = None;
            if !self.panel.is_open() {
                self.open_panel(false);
            }
        } else if pairing(&before) && !pairing(&now) && !self.panel.is_focused() {
            self.open_panel(false); // show how it ended
            self.close_in(6000);
        } else if now.capturing && !before.capturing && now.link == Link::Nearby {
            self.open_panel(true); // the permission is there; go on with the next step
        }

        if (now.controlling, now.controlled) != (before.controlling, before.controlled) {
            if self.panel.is_open() {
                if now.controlling {
                    self.close_in(900); // long enough to see the mark move
                }
            } else if let Some((theirs, words)) = note(&before, &now) {
                let os_is_mac = MAC != theirs;
                self.panel.show_note(&self.tray, os_is_mac, &words);
                self.hide_note_at = Some(Instant::now() + Duration::from_millis(1500));
            }
        }
    }

    fn draw_icon(&mut self) {
        let now = &self.before;
        let _ = self.tray.set_tooltip(Some(format!("Abrakeydabra: {}", summary(now))));
        let look = match (now.link, now.controlling) {
            (_, true) => Look::Away,
            (Link::Connected, _) if now.capturing => Look::Ready,
            _ => Look::Off,
        };
        if self.look != Some(look) {
            const SIZE: u32 = 36;
            let template = MAC && look != Look::Away;
            match Icon::from_rgba(icon::tray(SIZE, look, MAC), SIZE, SIZE) {
                Ok(image) => desktop::set_icon(&self.tray, image, template),
                Err(e) => log::warn!("icon: {e}"),
            }
            self.look = Some(look);
        }
    }

    fn draw_panel(&self) {
        if !self.ready {
            return;
        }
        let mut state = json!(self.before);
        let more = json!({
            "os": if MAC { "mac" } else { "windows" },
            "theme": self.panel.theme(),
            "me": platform::machine_name(),
            "dials": self.engine.dials(),
            "address": self.address,
            "fresh": self.before.fresh && !self.used,
            "hotkey": self.config.hotkey,
            "swap": self.config.swap_ctrl_cmd,
            "pointer": self.config.pointer_speed,
            "scroll": self.config.scroll_speed,
            "login": self.login,
            "version": env!("CARGO_PKG_VERSION"),
            "update": self.update,
        });
        if let (Value::Object(state), Value::Object(more)) = (&mut state, more) {
            state.extend(more);
        }
        self.panel.run(&format!("update({state})"));
    }

    fn open_panel(&mut self, focus: bool) {
        self.close_at = None;
        self.unload_at = None;
        if !self.ready {
            self.opening = Some(focus);
            if let Err(e) = self.panel.load() {
                log::error!("{e:#}");
                self.opening = None;
                desktop::message("Abrakeydabra cannot show its window", &format!("{e:#}"));
            }
            return;
        }
        // Things only looked up when someone will see them.
        self.login = desktop::starts_at_login();
        self.address = discovery::my_addresses().into_iter().next().unwrap_or_default();
        self.draw_panel();
        self.hide_note_at = None;
        self.panel.open(&self.tray, focus);
    }

    fn icon_clicked(&mut self) {
        if self.panel.is_open() {
            self.close_panel();
        } else if !self.panel.just_closed() {
            self.open_panel(true);
        }
    }

    fn close_panel(&mut self) {
        self.close_at = None;
        self.panel.close();
        self.unload_at = Some(Instant::now() + KEEP);
    }

    fn close_in(&mut self, ms: u64) {
        self.close_at = Some(Instant::now() + Duration::from_millis(ms));
    }

    /// Nothing needs watching while the window is closed.
    fn next_tick(&self) -> Option<Instant> {
        let look = self.panel.is_open().then(|| Instant::now() + Duration::from_millis(100));
        look.into_iter().chain(self.close_at).chain(self.hide_note_at).chain(self.unload_at).min()
    }

    fn tick(&mut self) {
        let is_up = |at: &mut Option<Instant>| at.take_if(|t| *t <= Instant::now()).is_some();
        let time_is_up = is_up(&mut self.close_at);
        if (time_is_up || self.panel.was_left()) && self.panel.is_open() {
            self.close_panel();
        }
        if is_up(&mut self.hide_note_at) {
            self.panel.hide_note();
        }
        if is_up(&mut self.unload_at) && !self.panel.is_open() && self.panel.is_loaded() {
            if pairing(&self.before) {
                self.unload_at = Some(Instant::now() + KEEP); // the page knows how it began
                return;
            }
            self.ready = false;
            self.panel.unload();
            self.engine.browse(false);
        }
    }

    /// Returns true when it is time to quit.
    fn panel_says(&mut self, text: &str) -> bool {
        let Ok((action, value)) = serde_json::from_str::<(String, Value)>(text) else { return false };
        match action.as_str() {
            "ready" => {
                self.ready = true;
                self.draw_panel();
                if let Some(focus) = self.opening.take() {
                    let close_at = self.close_at;
                    self.open_panel(focus);
                    self.close_at = close_at;
                }
            }
            "height" => self.panel.set_height(&self.tray, value.as_f64().unwrap_or(200.0)),
            "close" => self.close_panel(),
            "quit" => return true,
            "switch" => self.engine.switch(),
            "browse" => self.engine.browse(value == true),
            "connect" => self.engine.connect(value.as_str().unwrap_or_default()),
            "connect-address" => self.engine.connect_address(value.as_str().unwrap_or_default()),
            "allow" => self.engine.answer(true),
            "refuse" => self.engine.answer(false),
            "cancel" => self.engine.cancel_pairing(),
            "forget" => {
                if let Err(e) = self.engine.forget() {
                    desktop::message("Could not forget this computer", &format!("{e:#}"));
                }
            }
            "permission" => desktop::open_permissions(self.before.missing),
            "set" => self.set(&value),
            "settings-file" => {
                // Write it first, so there is something to edit.
                if let Err(e) = self.config.save().and_then(|path| desktop::open_text(&path)) {
                    desktop::message("Could not open the settings", &format!("{e:#}"));
                }
                self.settings_seen = settings_changed_at();
            }
            "log" => {
                if let Err(e) = config::log_file().and_then(|path| desktop::open_text(&path)) {
                    desktop::message("Could not open the log", &format!("{e:#}"));
                }
            }
            "update" => self.look_for_update(),
            // The address is here and not in the message, so the panel cannot choose it.
            "privacy" => {
                if let Err(e) = desktop::open_page(PRIVACY) {
                    desktop::message("Could not open the page", &format!("{e:#}\n\n{PRIVACY}"));
                }
            }
            other => log::warn!("the panel said {other:?}"),
        }
        false
    }

    /// Looks for a newer version, or installs the one that was found.
    fn look_for_update(&mut self) {
        let found = match &self.update {
            Update::Looking | Update::Getting | Update::Done => return,
            Update::Found { installs: false, .. } => {
                if let Err(e) = desktop::open_page(&update::page()) {
                    desktop::message("Could not open the page", &format!("{e:#}\n\n{}", update::page()));
                }
                return;
            }
            Update::Found { version, .. } => Some(version.clone()),
            Update::Idle | Update::None | Update::Failed { .. } => None,
        };
        self.update = if found.is_some() { Update::Getting } else { Update::Looking };
        self.draw_panel();
        let events = self.events.clone();
        std::thread::spawn(move || {
            let result = match found {
                Some(version) => update::install(&version).map(|()| Update::Done),
                None => update::newer().map(|newer| match newer {
                    Some(version) => Update::Found { version, installs: update::can_install() },
                    None => Update::None,
                }),
            };
            let _ = events.send_event(UserEvent::Update(result.unwrap_or_else(|e| {
                log::warn!("update: {e:#}");
                Update::Failed { why: e.to_string() }
            })));
        });
    }

    fn set(&mut self, values: &Value) {
        if let Some(on) = values["login"].as_bool() {
            if let Err(e) = desktop::set_start_at_login(on) {
                desktop::message("Could not change this setting", &format!("{e:#}"));
            }
            self.login = desktop::starts_at_login();
        } else {
            // The file may have changed since we last read it.
            let saved = Config::load().and_then(|mut c| {
                c.swap_ctrl_cmd = values["swap"].as_bool().unwrap_or(c.swap_ctrl_cmd);
                c.pointer_speed = values["pointer"].as_f64().unwrap_or(c.pointer_speed);
                c.scroll_speed = values["scroll"].as_f64().unwrap_or(c.scroll_speed);
                c.save()
            });
            if let Err(e) = saved {
                desktop::message("Could not save the settings", &format!("{e:#}"));
            }
            self.reload();
        }
        self.draw_panel();
    }

    fn check_settings_file(&mut self) {
        if settings_changed_at() != self.settings_seen {
            self.reload();
            self.draw_panel();
        }
    }

    fn reload(&mut self) {
        self.settings_seen = settings_changed_at();
        match self.engine.reload().and_then(|()| Config::load()) {
            Ok(config) => self.config = config,
            Err(e) => desktop::message("There is a mistake in the settings file", &format!("{e:#}")),
        }
    }
}

fn settings_changed_at() -> Option<SystemTime> {
    std::fs::metadata(config::file().ok()?).ok()?.modified().ok()
}

fn pairing(status: &Status) -> bool {
    matches!(status.link, Link::Asking | Link::Asked | Link::Confirm)
}

/// What to say after a switch, and whether it is about the other computer.
fn note(before: &Status, now: &Status) -> Option<(bool, String)> {
    let peer = short(if now.peer.is_empty() { &before.peer } else { &now.peer });
    Some(match (before, now) {
        (_, Status { controlling: true, .. }) => (true, format!("Controlling {peer}")),
        (Status { controlling: true, .. }, _) => (false, format!("Back on {HERE}")),
        (_, Status { controlled: true, .. }) => (true, format!("{peer} is controlling {HERE}")),
        (Status { controlled: true, .. }, _) => (true, format!("{peer} left")),
        _ => return None,
    })
}

fn summary(now: &Status) -> String {
    let peer = short(&now.peer);
    match now.link {
        _ if !now.capturing && MAC => "needs a permission".into(),
        Link::Nearby => "not connected yet".into(),
        Link::Asking | Link::Confirm => format!("connecting to {peer}"),
        Link::Asked => format!("{peer} wants to connect"),
        Link::Waiting => format!("looking for {peer}"),
        Link::Connected if now.controlling => format!("controlling {peer}"),
        Link::Connected => format!("connected to {peer}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes() {
        let status = |controlling, controlled| Status {
            link: Link::Connected,
            peer: "MacBook-Air.local".into(),
            known: None,
            fresh: false,
            nearby: vec![],
            number: String::new(),
            problem: None,
            error: None,
            controlling,
            controlled,
            asking: false,
            capturing: true,
            missing: None,
        };
        let say = |a, b| note(&a, &b).map(|(_, words)| words);
        assert_eq!(say(status(false, false), status(true, false)).unwrap(), "Controlling MacBook-Air");
        assert_eq!(say(status(true, false), status(false, false)).unwrap(), format!("Back on {HERE}"));
        assert_eq!(say(status(false, true), status(true, false)).unwrap(), "Controlling MacBook-Air");
        assert_eq!(say(status(false, true), status(false, false)).unwrap(), "MacBook-Air left");
        assert_eq!(summary(&status(false, true)), "connected to MacBook-Air");
    }
}
