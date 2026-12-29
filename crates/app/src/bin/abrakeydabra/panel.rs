//! The window next to the icon. It shows the web files in `ui/` with the web
//! view that both systems already have, so nothing has to be downloaded and the
//! same files can be tried in a browser.

use crate::{MAC, UserEvent, desktop};
use abrakeydabra::config;
use anyhow::{Context, Result};
use std::time::{Duration, Instant};
use tao::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use tao::event_loop::{EventLoopProxy, EventLoopWindowTarget};
use tao::window::{Theme, Window, WindowBuilder};
use tray_icon::TrayIcon;
use wry::{WebContext, WebView, WebViewBuilder};

const WIDTH: f64 = 320.0;
const GAP: f64 = 8.0;

/// The page. It takes several processes and far more memory than everything
/// else together, so it is only there while it may be needed.
struct Web {
    view: WebView, // goes first
    _context: WebContext,
}

pub struct Panel {
    web: Option<Web>,
    window: Window,
    events: EventLoopProxy<UserEvent>,
    note: Option<desktop::Note>,
    open: bool,
    /// As tall as what the page shows.
    height: f64,
    /// Where the icon was when the window opened: left, top, width, height.
    icon: Option<Rect>,
    was_in_front: bool,
    /// It opened for the person, who then clicked somewhere else before it
    /// got to the front. A question from another computer stays instead.
    may_miss_focus: bool,
    opened_at: Option<Instant>,
    closed_at: Option<Instant>,
}

impl Panel {
    pub fn new(target: &EventLoopWindowTarget<UserEvent>, events: EventLoopProxy<UserEvent>) -> Result<Self> {
        let window = desktop::style(
            WindowBuilder::new()
                .with_title("Abrakeydabra")
                .with_inner_size(LogicalSize::new(WIDTH, 200.0))
                .with_decorations(false)
                .with_resizable(false)
                .with_always_on_top(true)
                .with_visible(false)
                .with_focused(false),
        )
        .build(target)?;
        Ok(Panel {
            web: None,
            window,
            events,
            note: None,
            open: false,
            height: 200.0,
            icon: None,
            was_in_front: false,
            may_miss_focus: false,
            opened_at: None,
            closed_at: None,
        })
    }

    pub fn is_loaded(&self) -> bool {
        self.web.is_some()
    }

    /// The page says "ready" when it can be used.
    pub fn load(&mut self) -> Result<()> {
        if self.web.is_some() {
            return Ok(());
        }
        // Without a place of its own, Windows' web view creates a folder next
        // to the program.
        let mut context = WebContext::new(Some(config::dir()?.join("webview")));
        // A Mac has its own font. Inter is for Windows, where it may be missing.
        let inter = if MAC { "" } else { include_str!("../../../../../ui/inter.css") };
        let page = include_str!("../../../../../ui/app.html")
            .replace(r#"<link rel="stylesheet" href="inter.css">"#, &format!("<style>{inter}</style>"))
            .replace(
                r#"<link rel="stylesheet" href="panel.css">"#,
                &format!("<style>{}</style>", include_str!("../../../../../ui/panel.css")),
            )
            .replace(
                r#"<script src="icons.js"></script>"#,
                &format!("<script>{}</script>", include_str!("../../../../../ui/icons.js")),
            )
            .replace(
                r#"<script src="panel.js"></script>"#,
                &format!("<script>{}</script>", include_str!("../../../../../ui/panel.js")),
            );
        let events = self.events.clone();
        let view = desktop::style_web(WebViewBuilder::new_with_web_context(&mut context))
            .with_html(page)
            .with_incognito(true) // it has nothing to store
            .with_accept_first_mouse(true)
            .with_ipc_handler(move |request| {
                let _ = events.send_event(UserEvent::Panel(request.into_body()));
            })
            // The page never leads anywhere.
            .with_navigation_handler(|url| url.starts_with("about:") || url.starts_with("data:"))
            .build(&self.window)
            .context(if MAC {
                "cannot show the window"
            } else {
                "This needs the Microsoft Edge WebView2 Runtime. Get it from \
                 https://developer.microsoft.com/microsoft-edge/webview2"
            })?;
        // Last, because the web view replaces what was in the window.
        desktop::finish(&self.window);
        self.web = Some(Web { view, _context: context });
        Ok(())
    }

    pub fn unload(&mut self) {
        self.web = None;
    }

    pub fn is_open(&self) -> bool {
        self.open
    }
    pub fn is_focused(&self) -> bool {
        self.is_open() && desktop::in_front(&self.window)
    }
    /// True once, when the person turns to something else. This asks the
    /// system instead of using focus events: on Windows those already say
    /// "lost" when the page inside the window gets the keyboard.
    pub fn was_left(&mut self) -> bool {
        let now = self.is_focused();
        self.may_miss_focus &= !now;
        if self.may_miss_focus && self.is_open() && desktop::clicked_elsewhere(&self.window) {
            return true;
        }
        std::mem::replace(&mut self.was_in_front, now) && !now && self.is_open()
    }
    /// A click on the icon first takes the focus away, which closes the panel.
    /// The click itself must not open it again.
    pub fn just_closed(&self) -> bool {
        self.closed_at.is_some_and(|t| t.elapsed() < Duration::from_millis(400))
    }
    pub fn theme(&self) -> &'static str {
        if self.window.theme() == Theme::Dark { "dark" } else { "light" }
    }

    pub fn run(&self, script: &str) {
        if let Some(Err(e)) = self.web.as_ref().map(|w| w.view.evaluate_script(script)) {
            log::warn!("panel: {e}");
        }
    }

    pub fn open(&mut self, tray: &TrayIcon, focus: bool) {
        self.hide_note();
        self.open = true;
        self.may_miss_focus = focus;
        self.opened_at = Some(Instant::now());
        self.run("showPanel()");
        self.place(tray, (WIDTH, self.height), false);
        desktop::show(&self.window, focus);
        if focus && let Some(w) = &self.web {
            let _ = w.view.focus();
        }
    }

    pub fn set_height(&mut self, tray: &TrayIcon, height: f64) {
        self.height = height.clamp(60.0, 640.0);
        if self.is_open() {
            // What the page says right after opening is only its first size.
            let gently = self.opened_at.is_some_and(|t| t.elapsed() > Duration::from_millis(150));
            self.place(tray, (WIDTH, self.height), gently);
        }
    }

    /// A short message, such as "Controlling DESKTOP", in the color of the
    /// computer it is about. Drawn without the page: it comes with every switch
    /// and has to be there at once.
    pub fn show_note(&mut self, tray: &TrayIcon, mac: bool, words: &str) {
        let (icon, screens) = (icon_place(tray), self.screens());
        let place = |size| find(&screens, icon).map(|(screen, icon)| (screen.beside(icon, size), screen.scale));
        self.note.get_or_insert_with(desktop::Note::new).show(mac, words, place);
    }

    pub fn hide_note(&self) {
        if let Some(note) = &self.note {
            note.hide();
        }
    }

    pub fn close(&mut self) {
        if self.is_open() {
            self.closed_at = Some(Instant::now());
            self.run("closePanel()");
        }
        self.open = false;
        desktop::hide(&self.window);
    }

    /// Next to the icon, wherever the menu bar or taskbar is. While it is open
    /// the window stays there, even if other icons push this one aside.
    fn place(&mut self, tray: &TrayIcon, (w, h): (f64, f64), gently: bool) {
        if !gently {
            self.icon = icon_place(tray);
        }
        let screens = self.screens();
        let Some((screen, icon)) = find(&screens, self.icon) else { return };
        let (x, y) = screen.beside(icon, (w, h));
        desktop::place(&self.window, (x, y, w * screen.unit, h * screen.unit), gently);
    }

    fn screens(&self) -> Vec<Screen> {
        self.window.available_monitors().map(|m| Screen::new(&m)).collect()
    }
}

fn icon_place(tray: &TrayIcon) -> Option<Rect> {
    tray.rect().map(|r| (r.position.x, r.position.y, r.size.width as f64, r.size.height as f64))
}

/// The screen with the icon, and where on it. No icon to be found: nothing,
/// which means the corner where it usually is.
fn find(screens: &[Screen], icon: Option<Rect>) -> Option<(&Screen, Option<Rect>)> {
    let around = |s: &&Screen| icon.is_some_and(|i| s.contains(s.convert(i)));
    let screen = screens.iter().find(around).or(screens.first())?;
    Some((screen, icon.map(|i| screen.convert(i)).filter(|&i| screen.contains(i))))
}

type Rect = (f64, f64, f64, f64);

/// Windows places things in real pixels across all screens, macOS in points.
/// `unit` is how many of those one point is.
struct Screen {
    area: Rect,
    scale: f64,
    unit: f64,
}

impl Screen {
    fn new(m: &tao::monitor::MonitorHandle) -> Self {
        let (PhysicalPosition { x, y }, PhysicalSize { width, height }) = (m.position(), m.size());
        let scale = m.scale_factor();
        let mut s = Screen { area: (0.0, 0.0, 0.0, 0.0), scale, unit: if MAC { 1.0 } else { scale } };
        s.area = s.convert((x as f64, y as f64, width as f64, height as f64));
        s
    }
    fn convert(&self, (x, y, w, h): Rect) -> Rect {
        let k = self.unit / self.scale;
        (x * k, y * k, w * k, h * k)
    }
    fn contains(&self, (x, y, w, h): Rect) -> bool {
        let (sx, sy, sw, sh) = self.area;
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        cx >= sx && cx < sx + sw && cy >= sy && cy < sy + sh
    }
    fn beside(&self, icon: Option<Rect>, (w, h): (f64, f64)) -> (f64, f64) {
        let (sx, sy, sw, sh) = self.area;
        let (w, h, gap) = (w * self.unit, h * self.unit, GAP * self.unit);
        let bar = 48.0 * self.unit;
        let corner = if MAC { (sx + sw - gap, sy, 0.0, 24.0) } else { (sx + sw - gap, sy + sh - bar, 0.0, bar) };
        let (ix, iy, iw, ih) = icon.unwrap_or(corner);
        let x = (ix + iw / 2.0 - w / 2.0).clamp(sx + gap, sx + sw - w - gap);
        let below = iy + ih / 2.0 < sy + sh / 2.0;
        let y = if below { iy + ih + gap } else { iy - h - gap };
        (x, y.clamp(sy + gap, sy + sh - h - gap))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_beside_the_icon_and_stays_on_the_screen() {
        const SIZE: (f64, f64) = (340.0, 400.0);
        let screen = |unit| Screen { area: (0.0, 0.0, 1440.0 * unit, 900.0 * unit), scale: unit, unit };
        // Menu bar on top: below the icon, centered.
        assert_eq!(screen(1.0).beside(Some((1000.0, 0.0, 30.0, 24.0)), SIZE), (845.0, 32.0));
        // Taskbar at the bottom of a 200% screen: above it, not past the edge.
        let icon = (2800.0, 1720.0, 32.0, 64.0);
        assert_eq!(screen(2.0).beside(Some(icon), SIZE), (2880.0 - 680.0 - 16.0, 1720.0 - 800.0 - 16.0));
        // Unknown icon: still fully visible.
        let (x, y) = screen(1.0).beside(None, SIZE);
        assert!(x + SIZE.0 <= 1440.0 && y >= 0.0 && y + SIZE.1 <= 900.0);
    }
}
