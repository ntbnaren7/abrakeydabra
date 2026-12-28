//! The menu bar (macOS) and tray (Windows) front end.
#![windows_subsystem = "windows"] // no console window behind the tray icon

#[cfg_attr(target_os = "macos", path = "mac.rs")]
#[cfg_attr(windows, path = "windows.rs")]
mod desktop;

use abrakeydabra::config::{self, Config};
use abrakeydabra::engine::{Engine, Event, Link, Status};
use abrakeydabra::icon::{self, Look};
use abrakeydabra::platform;
use anyhow::Result;
use std::fs::File;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};
use tao::event::{Event as LoopEvent, StartCause};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tray_icon::menu::{CheckMenuItem, IsMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

const MAC: bool = cfg!(target_os = "macos");
const SPEEDS: [(&str, f64); 5] =
    [("Slowest", 0.5), ("Slower", 0.75), ("Normal", 1.0), ("Faster", 1.5), ("Fastest", 2.0)];

enum UserEvent {
    Engine(Event),
    Menu(MenuId),
    SettingsFile,
}

fn main() {
    if let Err(e) = run() {
        log::error!("{e:#}");
        desktop::message("Abrakeydabra could not start", &format!("{e:#}"));
    }
}

fn run() -> Result<()> {
    log_to_file()?;

    // macOS and Windows both insist that menus live on the main thread. This
    // loop owns it, and other threads reach it by posting events.
    let mut events = EventLoopBuilder::<UserEvent>::with_user_event().build();
    desktop::setup(&mut events);
    if let Err(e) = platform::prepare() {
        log::warn!("{e:#}");
    }

    let proxy = events.create_proxy();
    let p = Mutex::new(proxy.clone());
    MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
        let _ = p.lock().unwrap().send_event(UserEvent::Menu(e.id));
    })));
    let p = proxy.clone();
    std::thread::spawn(move || {
        let mut seen = settings_changed_at();
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let now = settings_changed_at();
            if now != seen && p.send_event(UserEvent::SettingsFile).is_err() {
                return; // the app is closing
            }
            seen = now;
        }
    });
    let p = Mutex::new(proxy);
    let engine = Engine::start(Arc::new(move |e| {
        let _ = p.lock().unwrap().send_event(UserEvent::Engine(e));
    }))?;

    let mut app: Option<App> = None;
    let mut engine = Some(engine);
    events.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            LoopEvent::NewEvents(StartCause::Init) => match App::new(engine.take().expect("runs once")) {
                Ok(mut a) => {
                    a.refresh();
                    if a.engine.status().link == Link::NotPaired && a.config.peer_key().is_err() {
                        a.pair(); // first launch: a silent new icon would be easy to miss
                    }
                    app = Some(a);
                }
                Err(e) => {
                    desktop::message("Abrakeydabra could not start", &format!("{e:#}"));
                    *flow = ControlFlow::Exit;
                }
            },
            LoopEvent::UserEvent(UserEvent::SettingsFile) => {
                if let Some(a) = &mut app {
                    a.check_settings_file();
                }
            }
            LoopEvent::UserEvent(UserEvent::Engine(e)) => {
                if let Some(a) = &mut app {
                    a.engine_event(e);
                }
            }
            LoopEvent::UserEvent(UserEvent::Menu(id)) => {
                if let Some(a) = &mut app
                    && a.clicked(&id)
                {
                    *flow = ControlFlow::Exit;
                }
            }
            _ => {}
        }
    })
}

/// A program without a terminal has nowhere to print, so keep the messages of
/// the latest run in a file.
fn log_to_file() -> Result<()> {
    std::fs::create_dir_all(config::dir()?)?;
    let file = File::create(config::log_file()?)?;
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"))
        .format_target(false)
        .target(env_logger::Target::Pipe(Box::new(file)))
        .init();
    std::panic::set_hook(Box::new(|info| log::error!("crashed: {info}")));
    Ok(())
}

struct App {
    engine: Engine,
    config: Config,
    settings_seen: Option<SystemTime>,
    tray: TrayIcon,
    look: Option<Look>,
    status: MenuItem,
    permission: MenuItem,
    switch: MenuItem,
    pair: MenuItem,
    swap: CheckMenuItem,
    pointer: Vec<CheckMenuItem>,
    scroll: Vec<CheckMenuItem>,
    login: CheckMenuItem,
    settings: MenuItem,
    log: MenuItem,
    quit: MenuItem,
}

impl App {
    fn new(engine: Engine) -> Result<Self> {
        let item = |text: &str| MenuItem::new(text, true, None);
        let check = |text: &str| CheckMenuItem::new(text, true, false, None);
        let speeds = || SPEEDS.iter().map(|(name, _)| check(name)).collect::<Vec<_>>();
        let submenu = |title: &str, items: &[CheckMenuItem]| {
            let items: Vec<&dyn IsMenuItem> = items.iter().map(|i| i as &dyn IsMenuItem).collect();
            Submenu::with_items(title, true, &items)
        };

        let status = MenuItem::new("Starting", false, None);
        let permission = item("");
        let switch = item("");
        let pair = item("");
        let swap = check(if MAC { "Swap Command and Ctrl" } else { "Swap Ctrl and Command" });
        let (pointer, scroll) = (speeds(), speeds());
        let login = check(if MAC { "Open at Login" } else { "Start with Windows" });
        let settings = item("Edit Settings File…");
        let log = item("Show Log");
        let quit = item("Quit Abrakeydabra");
        let line = PredefinedMenuItem::separator;

        let menu = Menu::with_items(&[
            &status,
            &permission,
            &line(),
            &switch,
            &line(),
            &pair,
            &line(),
            // These act on input arriving here, so each computer has its own.
            &MenuItem::new("When the other computer controls this one:", false, None),
            &swap,
            &submenu("Pointer Speed", &pointer)?,
            &submenu("Scroll Speed", &scroll)?,
            &line(),
            &login,
            &settings,
            &log,
            &line(),
            &quit,
        ])?;
        let tray = TrayIconBuilder::new().with_menu(Box::new(menu)).with_tooltip("Abrakeydabra").build()?;
        Ok(App {
            engine,
            config: Config::load()?,
            settings_seen: settings_changed_at(),
            tray,
            look: None,
            status,
            permission,
            switch,
            pair,
            swap,
            pointer,
            scroll,
            login,
            settings,
            log,
            quit,
        })
    }

    /// Make the icon and menu match reality.
    fn refresh(&mut self) {
        let now = self.engine.status();
        let text = status_text(&now);
        self.status.set_text(&text);
        let _ = self.tray.set_tooltip(Some(format!("Abrakeydabra: {text}")));

        let look = match (&now.link, now.controlling) {
            (_, true) => Look::Casting,
            (Link::Connected(_), _) if now.capturing => Look::Ready,
            _ => Look::Off,
        };
        if self.look != Some(look) {
            const SIZE: u32 = 36;
            let mono = MAC && look != Look::Casting;
            match Icon::from_rgba(icon::tray(SIZE, look, mono), SIZE, SIZE) {
                Ok(image) => desktop::set_icon(&self.tray, image, mono),
                Err(e) => log::warn!("icon: {e}"),
            }
            self.look = Some(look);
        }

        self.permission.set_enabled(!now.capturing);
        self.permission.set_text(match (now.capturing, MAC) {
            (true, _) => format!("Switch with {}", hotkey_text(&self.config.hotkey)),
            (false, true) => "Allow Keyboard Access…".into(),
            (false, false) => "Starting input capture…".into(),
        });
        self.switch.set_enabled(matches!(now.link, Link::Connected(_)) && now.capturing);
        self.switch.set_text(match (&now.link, now.controlling) {
            (_, true) => "Bring Keyboard and Pointer Back".into(),
            (Link::Connected(name), _) => format!("Send Keyboard and Pointer to {}", short(name)),
            _ => "Send Keyboard and Pointer".into(),
        });
        self.pair.set_enabled(now.link != Link::Pairing);
        self.pair.set_text(match now.link {
            Link::ShowingCode(_) => "Cancel Pairing",
            _ if MAC => "Pair with a Windows PC…",
            _ => "Pair with a Mac…",
        });

        self.swap.set_checked(self.config.swap_ctrl_cmd);
        for (items, value) in [(&self.pointer, self.config.pointer_speed), (&self.scroll, self.config.scroll_speed)] {
            for (item, (_, speed)) in items.iter().zip(SPEEDS) {
                item.set_checked(speed == value);
            }
        }
        self.login.set_checked(desktop::starts_at_login());
    }

    fn engine_event(&mut self, event: Event) {
        if let Event::Paired(result) = event {
            self.reload();
            self.refresh();
            match result {
                Ok(name) => desktop::message(
                    &format!("Paired with {}", short(&name)),
                    &format!(
                        "Press {} on either keyboard to send it, and its pointer, to the other computer. \
                         Press it again to come back.",
                        hotkey_text(&self.config.hotkey)
                    ),
                ),
                Err(problem) => desktop::message("Pairing did not work", &problem),
            }
        }
        self.refresh();
    }

    /// Returns true when it is time to quit.
    fn clicked(&mut self, id: &MenuId) -> bool {
        let index = |items: &[CheckMenuItem]| items.iter().position(|i| i.id() == id);
        if id == self.quit.id() {
            self.engine.stop();
            // Let the goodbye reach the other computer.
            std::thread::sleep(Duration::from_millis(100));
            return true;
        } else if id == self.switch.id() {
            self.engine.switch();
        } else if id == self.pair.id() {
            self.pair();
        } else if id == self.permission.id() {
            desktop::open_permissions();
        } else if id == self.swap.id() {
            self.change(|c| c.swap_ctrl_cmd = !c.swap_ctrl_cmd);
        } else if let Some(i) = index(&self.pointer) {
            self.change(|c| c.pointer_speed = SPEEDS[i].1);
        } else if let Some(i) = index(&self.scroll) {
            self.change(|c| c.scroll_speed = SPEEDS[i].1);
        } else if id == self.login.id() {
            if let Err(e) = desktop::set_start_at_login(!desktop::starts_at_login()) {
                desktop::message("Could not change this setting", &format!("{e:#}"));
            }
        } else if id == self.settings.id() {
            // Write it first, so there is something to edit.
            if let Err(e) = self.config.save().and_then(|path| desktop::open_text(&path)) {
                desktop::message("Could not open the settings", &format!("{e:#}"));
            }
            self.settings_seen = settings_changed_at();
        } else if id == self.log.id()
            && let Err(e) = config::log_file().and_then(|path| desktop::open_text(&path))
        {
            desktop::message("Could not open the log", &format!("{e:#}"));
        }
        self.refresh();
        false
    }

    /// The Mac shows a code and the PC enters it, because connecting *out* of
    /// Windows does not trigger its firewall question.
    fn pair(&mut self) {
        if matches!(self.engine.status().link, Link::ShowingCode(_)) {
            self.engine.cancel_pairing();
            return;
        }
        #[cfg(target_os = "macos")]
        match self.engine.show_code() {
            Ok(code) => {
                self.refresh();
                desktop::show_code(&platform::machine_name(), &code);
            }
            Err(e) => desktop::message("Could not start pairing", &format!("{e:#}")),
        }
        #[cfg(windows)]
        if let Some((address, code)) = desktop::ask_code() {
            self.engine.enter_code(address, code);
        }
    }

    fn change(&mut self, edit: impl FnOnce(&mut Config)) {
        edit(&mut self.config);
        if let Err(e) = self.config.save() {
            desktop::message("Could not save the settings", &format!("{e:#}"));
        }
        self.reload();
    }

    fn check_settings_file(&mut self) {
        if settings_changed_at() != self.settings_seen {
            self.reload();
            self.refresh();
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

fn status_text(now: &Status) -> String {
    match &now.link {
        _ if !now.capturing && MAC => "Needs permission to see the keyboard".into(),
        Link::NotPaired => "Not paired yet".into(),
        Link::Pairing => "Pairing…".into(),
        Link::ShowingCode(code) => format!("Pairing code: {code}"),
        Link::Waiting(name, None) => format!("Looking for {}…", short(name)),
        Link::Waiting(name, Some(problem)) => format!("Cannot connect to {}: {problem}", short(name)),
        Link::Connected(name) if now.controlling => format!("Controlling {}", short(name)),
        Link::Connected(name) if now.controlled => format!("Controlled by {}", short(name)),
        Link::Connected(name) => format!("Connected to {}", short(name)),
    }
}

/// "Narens-MacBook-Air.local" is an address; people want the name.
fn short(name: &str) -> &str {
    name.strip_suffix(".local").unwrap_or(name)
}

fn hotkey_text(hotkey: &str) -> String {
    let part = |p: &str| match (p.trim().to_lowercase().as_str(), MAC) {
        ("alt", true) => "Option".to_owned(),
        ("cmd" | "gui" | "win", true) => "Command".to_owned(),
        ("cmd" | "gui" | "win", false) => "Win".to_owned(),
        (p, _) => p[..1].to_uppercase() + &p[1..],
    };
    hotkey.split('+').map(part).collect::<Vec<_>>().join("+")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts() {
        assert_eq!(short("Narens-MacBook-Air.local"), "Narens-MacBook-Air");
        let alt = if MAC { "Option" } else { "Alt" };
        assert_eq!(hotkey_text("ctrl+alt+space"), format!("Ctrl+{alt}+Space"));
        let status = |link, capturing| status_text(&Status { link, controlling: false, controlled: true, capturing });
        assert_eq!(status(Link::Connected("PC".into()), true), "Controlled by PC");
        assert_eq!(status(Link::Waiting("PC".into(), None), true), "Looking for PC…");
    }
}
