#![cfg_attr(windows, windows_subsystem = "windows")]
//! DockBat: shows the battery level of a mouse paired with a Razer mouse dock in the menu bar
//! (macOS) or the notification area (Windows), and optionally on the dock's light ring.

mod color;
mod config;
mod device;
mod i18n;
mod icon;
mod protocol;
mod settings;
mod system;
mod transport;

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local};
use serde_json::{Value, json};
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{TrayIcon, TrayIconBuilder};

use config::Config;
use device::Reading;
use settings::{Message, SettingsWindow};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

/// How soon to look again when there is nothing to read (dock unplugged, mouse off, error),
/// so the reading shows up quickly once the mouse is back, even with a long interval.
const RETRY: Duration = Duration::from_secs(60);

#[derive(Debug)]
enum UserEvent {
    Menu(MenuEvent),
    Status(Result<Reading>, DateTime<Local>),
    ConfigReloaded(Config),
    /// A message from the settings page.
    Ipc(String),
}

/// Requests from the UI thread to the poller thread.
enum Cmd {
    Refresh,
    Config(Config),
    /// Preview mode: keep the dock on the colour of this battery level until `None`.
    Preview(Option<u8>),
}

fn main() {
    if std::env::args().any(|a| a == "--once") {
        std::process::exit(print_once());
    }

    let config = Config::load();
    #[cfg_attr(not(target_os = "macos"), allow(unused_mut))]
    let mut event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    #[cfg(target_os = "macos")]
    {
        use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
        // Menu bar only: no Dock icon.
        event_loop.set_activation_policy(ActivationPolicy::Accessory);
    }

    let proxy = event_loop.create_proxy();
    let menu_proxy = proxy.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |e| {
        let _ = menu_proxy.send_event(UserEvent::Menu(e));
    })));

    let (tx, rx) = mpsc::channel();
    {
        let (proxy, config) = (proxy.clone(), config.clone());
        thread::spawn(move || poller(rx, proxy, config));
    }

    let mut app = App {
        config,
        tx,
        proxy,
        ui: None,
        settings: None,
        last: None,
    };
    event_loop.run(move |event, target, flow| {
        *flow = ControlFlow::Wait;
        match event {
            // The tray icon must be created once the loop is running.
            Event::NewEvents(StartCause::Init) => app.ui = Some(Ui::new(&app.config)),
            Event::WindowEvent {
                window_id,
                event: WindowEvent::CloseRequested,
                ..
            } if app.settings.as_ref().is_some_and(|s| s.id() == window_id) => {
                app.settings = None;
                let _ = app.tx.send(Cmd::Preview(None));
            }
            Event::UserEvent(ev) => {
                if !app.handle(ev, target) {
                    *flow = ControlFlow::Exit;
                }
            }
            _ => {}
        }
    });
}

struct App {
    config: Config,
    tx: Sender<Cmd>,
    proxy: EventLoopProxy<UserEvent>,
    ui: Option<Ui>,
    settings: Option<SettingsWindow>,
    last: Option<(Result<Reading>, DateTime<Local>)>,
}

impl App {
    /// Returns false when the app should quit.
    fn handle(&mut self, ev: UserEvent, target: &EventLoopWindowTarget<UserEvent>) -> bool {
        match ev {
            UserEvent::Status(reading, at) => {
                self.last = Some((reading, at));
                self.show_reading();
            }
            UserEvent::ConfigReloaded(c) => {
                self.config = c;
                self.sync_settings();
                if let Some(s) = &self.settings {
                    s.send_state(&self.config, system::autostart_enabled());
                }
            }
            UserEvent::Menu(e) => match e.id().as_ref() {
                "quit" => return false,
                "refresh" => {
                    let _ = self.tx.send(Cmd::Refresh);
                }
                "light" => {
                    self.config.dock_light_sync = !self.config.dock_light_sync;
                    self.apply_config();
                    if let Some(s) = &self.settings {
                        s.send_state(&self.config, system::autostart_enabled());
                    }
                }
                "settings" => self.open_settings(target),
                _ => {}
            },
            UserEvent::Ipc(body) => match serde_json::from_str::<Message>(&body) {
                Ok(msg) => self.handle_page(msg),
                Err(e) => eprintln!("settings page sent {body:?}: {e}"),
            },
        }
        true
    }

    fn handle_page(&mut self, msg: Message) {
        match msg {
            Message::Ready => {
                if let Some(s) = &self.settings {
                    s.send_state(&self.config, system::autostart_enabled());
                    if let Some((r, at)) = &self.last {
                        s.send_reading(&reading_json(r, *at));
                    }
                }
            }
            Message::Config { config } => {
                self.config = config.sanitized();
                self.apply_config();
            }
            Message::Autostart { on } => {
                if let Err(e) = system::set_autostart(on) {
                    eprintln!("launch at login: {e}");
                }
                if let Some(s) = &self.settings {
                    s.send_autostart(system::autostart_enabled());
                }
            }
            Message::Preview { percent } => {
                let _ = self.tx.send(Cmd::Preview(percent.map(|p| p.min(100))));
            }
            Message::Refresh => {
                let _ = self.tx.send(Cmd::Refresh);
            }
        }
    }

    fn open_settings(&mut self, target: &EventLoopWindowTarget<UserEvent>) {
        if let Some(s) = &self.settings {
            s.focus();
            return;
        }
        match SettingsWindow::open(target, self.proxy.clone(), UserEvent::Ipc) {
            Ok(s) => self.settings = Some(s),
            Err(e) => eprintln!("settings window: {e}"),
        }
    }

    /// Persists the config, tells the poller (which re-reads at once) and updates the tray.
    fn apply_config(&mut self) {
        if let Err(e) = self.config.save() {
            eprintln!("saving settings: {e}");
        }
        let _ = self.tx.send(Cmd::Config(self.config.clone()));
        self.sync_settings();
        self.show_reading();
    }

    fn sync_settings(&self) {
        if let Some(ui) = &self.ui {
            ui.light.set_checked(self.config.dock_light_sync);
        }
    }

    fn show_reading(&mut self) {
        let Some((reading, at)) = &self.last else {
            return;
        };
        if let Some(ui) = &mut self.ui {
            ui.show(reading, *at, &self.config);
        }
        if let Some(s) = &self.settings {
            s.send_reading(&reading_json(reading, *at));
        }
    }
}

fn reading_json(reading: &Result<Reading>, at: DateTime<Local>) -> Value {
    let mut v = match reading {
        Ok(r) => serde_json::to_value(r).unwrap_or(Value::Null),
        Err(e) => json!({ "state": "error", "message": e.0 }),
    };
    v["updated"] = json!(at.format("%H:%M").to_string());
    v
}

struct Ui {
    tray: TrayIcon,
    status: MenuItem,
    updated: MenuItem,
    light: CheckMenuItem,
    /// Keeps the macOS application menu (needed for copy/paste shortcuts in the settings
    /// window) alive.
    #[cfg(target_os = "macos")]
    _app_menu: Menu,
}

impl Ui {
    fn new(config: &Config) -> Self {
        let status = MenuItem::new("…", false, None);
        let updated = MenuItem::new("", false, None);
        let light = CheckMenuItem::with_id(
            "light",
            i18n::dock_light(),
            true,
            config.dock_light_sync,
            None,
        );

        let menu = Menu::new();
        let _ = menu.append_items(&[
            &status,
            &updated,
            &MenuItem::with_id("refresh", i18n::refresh_now(), true, None),
            &PredefinedMenuItem::separator(),
            &light,
            &MenuItem::with_id("settings", i18n::settings(), true, None),
            &PredefinedMenuItem::separator(),
            &MenuItem::with_id("quit", i18n::quit(), true, None),
        ]);

        let builder = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("DockBat");
        #[cfg(target_os = "macos")]
        let builder = builder
            .with_icon_templated(icon::mouse_template())
            .with_title("…");
        #[cfg(not(target_os = "macos"))]
        let builder = builder.with_icon(icon::number(None, [200, 200, 200], false));
        let tray = builder.build().expect("failed to create tray icon");

        Self {
            tray,
            status,
            updated,
            light,
            #[cfg(target_os = "macos")]
            _app_menu: app_menu(),
        }
    }

    fn show(&mut self, reading: &Result<Reading>, at: DateTime<Local>, config: &Config) {
        let (line, short, percent, charging) = match reading {
            Ok(Reading::Mouse {
                mouse,
                percent,
                charging,
                ..
            }) => {
                let line = if *charging {
                    format!("{mouse}: {percent}% ({})", i18n::charging())
                } else {
                    format!("{mouse}: {percent}%")
                };
                (
                    line,
                    format!("{}{percent}%", if *charging { "⚡" } else { "" }),
                    Some(*percent),
                    *charging,
                )
            }
            Ok(Reading::MouseOffline { mouse, .. }) => {
                let line = format!("{} {}", mouse.as_deref().unwrap_or(""), i18n::mouse_off());
                (line.trim().to_string(), "--".into(), None, false)
            }
            Ok(Reading::NoDock) => (i18n::no_dock().into(), "--".into(), None, false),
            Err(e) => (format!("{}: {e}", i18n::error()), "!".into(), None, false),
        };
        self.status.set_text(&line);
        self.updated
            .set_text(format!("{} {}", i18n::updated(), at.format("%H:%M")));
        let _ = self.tray.set_tooltip(Some(format!("DockBat — {line}")));

        #[cfg(target_os = "macos")]
        {
            let _ = (percent, charging, config);
            self.tray.set_title(Some(short));
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = short;
            let color = percent.map_or([200, 200, 200], |p| config.light.color(p).0);
            let _ = self
                .tray
                .set_icon(Some(icon::number(percent, color, charging)));
        }
    }
}

/// An application menu with the standard Edit items: an accessory (menu-bar-only) app has
/// no visible menu, but WKWebView only gets ⌘C / ⌘V / ⌘A through one.
#[cfg(target_os = "macos")]
fn app_menu() -> Menu {
    use tray_icon::menu::Submenu;
    let menu = Menu::new();
    let app = Submenu::with_items("DockBat", true, &[&PredefinedMenuItem::close_window(None)]);
    let edit = Submenu::with_items(
        "Edit",
        true,
        &[
            &PredefinedMenuItem::undo(None),
            &PredefinedMenuItem::redo(None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::cut(None),
            &PredefinedMenuItem::copy(None),
            &PredefinedMenuItem::paste(None),
            &PredefinedMenuItem::select_all(None),
        ],
    );
    if let (Ok(app), Ok(edit)) = (app, edit) {
        let _ = menu.append_items(&[&app, &edit]);
    }
    menu.init_for_nsapp();
    menu
}

/// Background thread: reads the dock every `interval_minutes` (or on demand), keeps the
/// dock's light ring on the colour of the current level, and reports to the UI thread.
fn poller(rx: Receiver<Cmd>, proxy: EventLoopProxy<UserEvent>, mut config: Config) {
    let mut mtime = Config::modified();
    // Battery level whose colour the settings page asked to show on the dock, if any.
    let mut previewing: Option<u8> = None;
    loop {
        // Pick up edits made to the config file by hand.
        let now_mtime = Config::modified();
        if now_mtime != mtime {
            mtime = now_mtime;
            let fresh = Config::load();
            if fresh != config {
                config = fresh;
                let _ = proxy.send_event(UserEvent::ConfigReloaded(config.clone()));
            }
        }

        let reading = device::read().map(|(reading, dock)| {
            // The colour is written on every reading (not stored in the dock's flash, so this
            // is free) so the ring is right again after the dock was power-cycled, e.g. by
            // sleep. While the settings page previews a level, that level wins.
            let level = match (&reading, previewing) {
                (_, Some(p)) => Some(p),
                (Reading::Mouse { percent, .. }, None) if config.dock_light_sync => Some(*percent),
                _ => None,
            };
            if let (Some(level), Some(mut dock)) = (level, dock)
                && let Err(e) =
                    protocol::set_dock_color(dock.io.as_mut(), config.light.dock_color(level).0)
            {
                eprintln!("dock lighting: {e}");
            }
            reading
        });

        let full = Duration::from_secs(u64::from(config.interval_minutes) * 60);
        let wait = if matches!(reading, Ok(Reading::Mouse { .. })) {
            full
        } else {
            full.min(RETRY)
        };
        if proxy
            .send_event(UserEvent::Status(reading, Local::now()))
            .is_err()
        {
            return;
        }

        let deadline = Instant::now() + wait;
        loop {
            match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(Cmd::Preview(Some(p))) => {
                    previewing = Some(p);
                    preview(&config, p);
                }
                Ok(Cmd::Preview(None)) => {
                    // Leaving preview mode re-reads at once, which puts the real colour back.
                    if previewing.take().is_some() {
                        break;
                    }
                }
                Ok(Cmd::Refresh) | Err(RecvTimeoutError::Timeout) => break,
                Ok(Cmd::Config(c)) => {
                    config = c;
                    mtime = Config::modified();
                    break;
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }
}

fn preview(config: &Config, percent: u8) {
    match transport::open_dock() {
        Ok(Some(mut dock)) => {
            if let Err(e) =
                protocol::set_dock_color(dock.io.as_mut(), config.light.dock_color(percent).0)
            {
                eprintln!("preview: {e}");
            }
        }
        Ok(None) => {}
        Err(e) => eprintln!("preview: {e}"),
    }
}

/// `dockbat --once`: print one reading and exit. Handy for bug reports.
fn print_once() -> i32 {
    match device::read() {
        Ok((
            Reading::Mouse {
                dock,
                mouse,
                percent,
                raw,
                charging,
            },
            _,
        )) => {
            println!("{mouse} via {dock}: {percent}% (raw {raw}/255), charging: {charging}");
            0
        }
        Ok((other, _)) => {
            println!("{other:?}");
            0
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}
