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
const NOTE_HEIGHT: f64 = 38.0;
const GAP: f64 = 8.0;

#[derive(Clone, Copy, PartialEq)]
enum Shows {
    Nothing,
    Panel,
    Note,
}

pub struct Panel {
    web: WebView,
    window: Window,
    _context: WebContext,
    shows: Shows,
    /// As tall as what the page shows.
    height: f64,
    /// Where the icon was when the window opened: left, top, width, height.
    icon: Option<Rect>,
    was_in_front: bool,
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
        let web = desktop::style_web(WebViewBuilder::new_with_web_context(&mut context))
            .with_html(page)
            .with_accept_first_mouse(true)
            .with_ipc_handler(move |request| {
                let _ = events.send_event(UserEvent::Panel(request.into_body()));
            })
            // The page never leads anywhere.
            .with_navigation_handler(|url| url.starts_with("about:") || url.starts_with("data:"))
            .build(&window)
            .context(if MAC {
                "cannot show the window"
            } else {
                "This needs the Microsoft Edge WebView2 Runtime. Get it from \
                 https://developer.microsoft.com/microsoft-edge/webview2"
            })?;
        // Last, because the web view replaces what was in the window.
        desktop::finish(&window);
        Ok(Panel {
            web,
            window,
            _context: context,
            shows: Shows::Nothing,
            height: 200.0,
            icon: None,
            was_in_front: false,
            opened_at: None,
            closed_at: None,
        })
    }

    pub fn is_open(&self) -> bool {
        self.shows == Shows::Panel
    }
    pub fn is_focused(&self) -> bool {
        self.is_open() && desktop::in_front(&self.window)
    }
    /// True once, when the person turns to something else. This asks the
    /// system instead of using focus events: on Windows those already say
    /// "lost" when the page inside the window gets the keyboard.
    pub fn was_left(&mut self) -> bool {
        let now = self.is_focused();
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
        if let Err(e) = self.web.evaluate_script(script) {
            log::warn!("panel: {e}");
        }
    }

    pub fn open(&mut self, tray: &TrayIcon, focus: bool) {
        self.shows = Shows::Panel;
        self.opened_at = Some(Instant::now());
        self.run("showPanel()");
        desktop::click_through(&self.window, false);
        self.place(tray, (WIDTH, self.height), false);
        desktop::show(&self.window, focus);
        if focus {
            let _ = self.web.focus();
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

    /// The page has laid out a note and says how wide it is.
    pub fn show_note(&mut self, tray: &TrayIcon, width: f64) {
        if self.is_open() {
            return;
        }
        self.shows = Shows::Note;
        // Never in the way: clicks go to whatever is behind it.
        desktop::click_through(&self.window, true);
        self.place(tray, (width.clamp(60.0, 480.0), NOTE_HEIGHT), false);
        desktop::show(&self.window, false);
    }

    pub fn close(&mut self) {
        if self.is_open() {
            self.closed_at = Some(Instant::now());
            self.run("closePanel()");
        }
        self.shows = Shows::Nothing;
        desktop::hide(&self.window);
    }

    /// Next to the icon, wherever the menu bar or taskbar is. While it is open
    /// the window stays there, even if other icons push this one aside.
    fn place(&mut self, tray: &TrayIcon, (w, h): (f64, f64), gently: bool) {
        if !gently {
            let rect = tray.rect();
            self.icon = rect.map(|r| (r.position.x, r.position.y, r.size.width as f64, r.size.height as f64));
        }
        let icon = self.icon;
        let screens: Vec<_> = self.window.available_monitors().map(|m| Screen::new(&m)).collect();
        let around = |s: &&Screen| icon.is_some_and(|i| s.contains(s.convert(i)));
        let Some(screen) = screens.iter().find(around).or(screens.first()) else { return };
        // No icon to be found: the corner where it usually is.
        let icon = icon.map(|i| screen.convert(i)).filter(|&i| screen.contains(i));
        let (x, y) = screen.beside(icon, (w, h));
        desktop::place(&self.window, (x, y, w * screen.unit, h * screen.unit), gently);
    }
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
