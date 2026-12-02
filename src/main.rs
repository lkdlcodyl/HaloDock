#![cfg_attr(windows, windows_subsystem = "windows")]
//! Halo Dock: shows the battery level of a mouse paired with a Razer mouse dock in the menu bar
//! (macOS) or the notification area (Windows), and optionally on the dock's light ring.

mod color;
mod config;
mod device;
mod i18n;
mod icon;
mod lighting;
mod log;
#[cfg(target_os = "macos")]
mod menu_bar;
mod power;
mod protocol;
mod settings;
mod system;
mod transport;

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use chrono::{DateTime, Local};
use serde_json::{Value, json};
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{TrayIcon, TrayIconBuilder};

use config::Config;
use device::Reading;
use lighting::{DockTarget, MouseTarget, Tracker};
use log::log;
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
/// so the reading and the lighting are back quickly, even with a long interval. Looking for
/// an absent dock is a lookup of a few microseconds.
const RETRY: Duration = Duration::from_secs(15);
/// After the computer wakes, macOS may reset the dock (power-cycling its USB port) some
/// seconds after it already accepted the lighting, leaving it on its stored "off". So for
/// `WAKE_WINDOW` the dock's lighting is sent again every `WAKE_RETRY`, whatever happened
/// before. (The mouse is not reset this way, and re-sending would restart its animations.)
const WAKE_RETRY: Duration = Duration::from_secs(5);
const WAKE_WINDOW: Duration = Duration::from_secs(60);
/// How often the poller checks the clocks for a wake-up it was not told about.
const CLOCK_CHECK: Duration = Duration::from_secs(30);
/// A gap between the wall clock and the monotonic clock this large means the computer slept.
const SLEPT: Duration = Duration::from_secs(20);
/// After a sleep notice, being awake this long means the computer did not sleep after all.
const STAY_ASLEEP: Duration = Duration::from_secs(120);

#[derive(Debug)]
enum UserEvent {
    Menu(MenuEvent),
    Status(Result<Reading>, DateTime<Local>),
    ConfigReloaded(Config),
    /// A message from the settings page.
    Ipc(String),
    /// The app was opened again while running (the way back to the settings when the tray
    /// item is hidden). Sent on Windows; macOS reports it as `Event::Reopen`.
    /// (`Power` below: true before the computer sleeps, false after it wakes.)
    #[cfg_attr(not(windows), allow(dead_code))]
    OpenSettings,
    Power(bool),
}

/// Requests from the UI thread to the poller thread.
enum Cmd {
    Refresh,
    Config(Config),
    /// Preview mode: keep the dock on the colour of this battery level until `None`.
    Preview(Option<u8>),
    /// The computer is about to sleep: switch the lights off and stop until `Wake`.
    Sleep,
    Wake,
}

fn main() {
    if std::env::args().any(|a| a == "--once") {
        std::process::exit(print_once());
    }

    let config = Config::load();
    system::migrate_autostart();
    log!("Halo Dock {} started", env!("CARGO_PKG_VERSION"));
    #[cfg_attr(not(target_os = "macos"), allow(unused_mut))]
    let mut event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    #[cfg(target_os = "macos")]
    {
        use tao::platform::macos::{ActivationPolicy, EventLoopExtMacOS};
        // Menu bar only: no Dock icon.
        event_loop.set_activation_policy(ActivationPolicy::Accessory);
    }

    let proxy = event_loop.create_proxy();
    // Windows: a second start of the app asks this one to show the settings, then exits.
    #[cfg(windows)]
    {
        let proxy = proxy.clone();
        if !system::single_instance(move || {
            let _ = proxy.send_event(UserEvent::OpenSettings);
        }) {
            return;
        }
    }
    {
        let proxy = proxy.clone();
        power::watch(move |sleeping| {
            let _ = proxy.send_event(UserEvent::Power(sleeping));
        });
    }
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
            // macOS: the app was opened again (Finder, Launchpad, Spotlight) while running.
            Event::Reopen { .. } => app.open_settings(target),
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
            UserEvent::OpenSettings => self.open_settings(target),
            UserEvent::Power(sleeping) => {
                log!(
                    "system notice: {}",
                    if sleeping { "will sleep" } else { "did wake" }
                );
                let _ = self.tx.send(if sleeping { Cmd::Sleep } else { Cmd::Wake });
            }
            UserEvent::ConfigReloaded(c) => {
                self.config = c;
                self.sync_settings();
                self.show_reading();
                if let Some(s) = &self.settings {
                    s.send_state(&self.config, system::autostart_enabled());
                }
            }
            UserEvent::Menu(e) => match e.id().as_ref() {
                "quit" => return self.quit(),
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
                Ok(msg) => return self.handle_page(msg),
                Err(e) => eprintln!("settings page sent {body:?}: {e}"),
            },
        }
        true
    }

    /// Returns false when the app should quit.
    fn handle_page(&mut self, msg: Message) -> bool {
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
            Message::Quit => return self.quit(),
        }
        true
    }

    /// Switches off the lighting Halo Dock controls, then returns false (quit).
    fn quit(&self) -> bool {
        log!("quit: lights off");
        let last = self.last.as_ref().and_then(|(r, _)| r.as_ref().ok());
        lights_off(&self.config, last);
        false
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

    fn sync_settings(&mut self) {
        if let Some(ui) = &mut self.ui {
            ui.light.set_checked(self.config.dock_light_sync);
            ui.set_visible(self.config.tray_visible);
        }
    }

    fn show_reading(&mut self) {
        let Some((reading, at)) = &self.last else {
            return;
        };
        if let Some(ui) = &mut self.ui {
            ui.show(reading, *at);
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
    /// Whether the item is shown in the menu bar / notification area.
    visible: bool,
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
            .with_tooltip("Halo Dock");
        #[cfg(target_os = "macos")]
        let builder = builder.with_icon(icon::menu_bar(None, false).icon_at(2.0));
        #[cfg(not(target_os = "macos"))]
        let builder = builder.with_icon(
            icon::tray(
                system::tray_icon_size(),
                None,
                false,
                false,
                system::taskbar_is_dark(),
            )
            .icon(),
        );
        let tray = builder.build().expect("failed to create tray icon");

        let mut ui = Self {
            tray,
            status,
            updated,
            light,
            visible: true,
            #[cfg(target_os = "macos")]
            _app_menu: app_menu(),
        };
        ui.set_visible(config.tray_visible);
        ui
    }

    fn set_visible(&mut self, visible: bool) {
        if visible != self.visible {
            self.visible = visible;
            let _ = self.tray.set_visible(visible);
        }
    }

    fn show(&mut self, reading: &Result<Reading>, at: DateTime<Local>) {
        let (line, percent, charging) = match reading {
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
                (line, Some(*percent), *charging)
            }
            Ok(Reading::MouseOffline { mouse, .. }) => {
                let line = format!("{} {}", mouse.as_deref().unwrap_or(""), i18n::mouse_off());
                (line.trim().to_string(), None, false)
            }
            Ok(Reading::NoDock) => (i18n::no_dock().into(), None, false),
            Err(e) => (format!("{}: {e}", i18n::error()), None, false),
        };
        self.status.set_text(&line);
        self.updated
            .set_text(format!("{} {}", i18n::updated(), at.format("%H:%M")));
        let _ = self.tray.set_tooltip(Some(format!("Halo Dock — {line}")));

        // The icon is a gauge of the level with the number inside. Hidden items are not drawn;
        // showing the item again redraws it from the latest reading.
        if !self.visible {
            return;
        }
        let number = Some(percent.map_or_else(|| "--".into(), |p| p.to_string()));
        let low = percent.is_some_and(|p| p < icon::LOW);
        #[cfg(target_os = "macos")]
        {
            menu_bar::show(&self.tray, &icon::menu_bar(percent, charging), number, low);
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (low, number);
            let img = icon::tray(
                system::tray_icon_size(),
                percent,
                charging,
                true,
                system::taskbar_is_dark(),
            );
            let _ = self.tray.set_icon(Some(img.icon()));
        }
    }
}

/// An application menu with the standard Edit items: an accessory (menu-bar-only) app has
/// no visible menu, but WKWebView only gets ⌘C / ⌘V / ⌘A through one.
#[cfg(target_os = "macos")]
fn app_menu() -> Menu {
    use tray_icon::menu::Submenu;
    let menu = Menu::new();
    let app = Submenu::with_items(
        "Halo Dock",
        true,
        &[&PredefinedMenuItem::close_window(None)],
    );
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
/// dock's light ring and the mouse lighting in step, and reports to the UI thread.
fn poller(rx: Receiver<Cmd>, proxy: EventLoopProxy<UserEvent>, mut config: Config) {
    let mut mtime = Config::modified();
    // Battery level whose colour the settings page asked to show on the dock, if any.
    let mut previewing: Option<u8> = None;
    let mut dock_light: Tracker<DockTarget> = Tracker::new("dock");
    let mut mouse_light: Tracker<MouseTarget> = Tracker::new("mouse");
    // The latest reading, so lighting changes can be applied without reading the battery again.
    let mut last: Option<Reading>;
    // The last battery level read, for the dock's colour while the mouse is asleep.
    let mut last_percent: Option<u8> = None;
    // End of the quick series of readings that follows a wake-up.
    let mut wake_until: Option<Instant> = None;
    // Applies the lighting for the latest reading again (after a settings change).
    let relight = |config: &Config,
                   last: &Option<Reading>,
                   previewing: Option<u8>,
                   last_percent: Option<u8>,
                   dock_light: &mut Tracker<DockTarget>,
                   mouse_light: &mut Tracker<MouseTarget>| {
        if let (Some(reading), Ok(Some(mut dock))) = (last, transport::open_dock()) {
            apply_lighting(
                dock.io.as_mut(),
                config,
                reading,
                previewing,
                last_percent,
                dock_light,
                mouse_light,
            );
        }
    };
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
            if let Reading::Mouse { percent, .. } = &reading {
                last_percent = Some(*percent);
            }
            match dock {
                Some(mut dock) => apply_lighting(
                    dock.io.as_mut(),
                    &config,
                    &reading,
                    previewing,
                    last_percent,
                    &mut dock_light,
                    &mut mouse_light,
                ),
                None => {
                    // Whatever was on the ring is gone with the dock; send it again when it is back.
                    dock_light.forget();
                    mouse_light.forget();
                }
            }
            reading
        });
        if let Err(e) = &reading {
            log!("reading failed: {e}");
        }
        last = reading.as_ref().ok().cloned();

        let online = matches!(reading, Ok(Reading::Mouse { .. }));
        let full = Duration::from_secs(u64::from(config.interval_minutes) * 60);
        if wake_until.is_some_and(|t| Instant::now() >= t) {
            log!(
                "wake-up series done (mouse {})",
                if online { "online" } else { "not reachable" }
            );
            wake_until = None;
        }
        let wait = if wake_until.is_some() {
            // Make the next reading send the dock's lighting again.
            dock_light.forget();
            WAKE_RETRY
        } else if online {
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
        let mut asleep: Option<Instant> = None;
        // The wait goes in steps of `CLOCK_CHECK` to notice a wake-up even without the
        // system's notice: the wall clock runs on through sleep, the monotonic clock does not.
        let (mut mono, mut wall) = (Instant::now(), SystemTime::now());
        loop {
            let timeout = match asleep {
                Some(_) => CLOCK_CHECK,
                None => deadline
                    .saturating_duration_since(Instant::now())
                    .min(CLOCK_CHECK),
            };
            let msg = rx.recv_timeout(timeout);
            let slept = wall
                .elapsed()
                .unwrap_or_default()
                .saturating_sub(mono.elapsed())
                > SLEPT;
            (mono, wall) = (Instant::now(), SystemTime::now());
            // Awake again: the clock jumped, or "asleep" has lasted a while of awake time (the
            // sleep was cancelled, or its wake notice was missed).
            if slept || asleep.is_some_and(|t| t.elapsed() > STAY_ASLEEP) {
                log!("woke up (noticed by the clock)");
                dock_light.forget();
                mouse_light.forget();
                wake_until = Some(Instant::now() + WAKE_WINDOW);
                break;
            }
            match msg {
                Ok(Cmd::Sleep) => {
                    log!("going to sleep: lights off");
                    lights_off(&config, last.as_ref());
                    dock_light.forget();
                    mouse_light.forget();
                    asleep = Some(Instant::now());
                }
                Ok(Cmd::Wake) => {
                    log!("woke up");
                    dock_light.forget();
                    mouse_light.forget();
                    wake_until = Some(Instant::now() + WAKE_WINDOW);
                    break;
                }
                Err(RecvTimeoutError::Timeout) if asleep.is_some() || Instant::now() < deadline => {
                }
                // While asleep only settings are taken in; nothing is lit or read.
                Ok(Cmd::Config(c)) if asleep.is_some() => {
                    config = c;
                    mtime = Config::modified();
                }
                Ok(_) if asleep.is_some() => {}
                Ok(Cmd::Preview(Some(p))) => {
                    previewing = Some(p);
                    if let Ok(Some(mut dock)) = transport::open_dock() {
                        let io = dock.io.as_mut();
                        dock_light.update(
                            lighting::dock_target(&config, None, previewing),
                            |t, off| {
                                Ok((!off || lighting::dock_off(io, true)?)
                                    && lighting::apply_dock(io, t)?)
                            },
                        );
                    }
                }
                Ok(Cmd::Preview(None)) => {
                    // Leaving preview mode re-reads at once, which puts the real lighting back.
                    if previewing.take().is_some() {
                        dock_light.forget();
                        break;
                    }
                }
                Ok(Cmd::Refresh) | Err(RecvTimeoutError::Timeout) => break,
                Ok(Cmd::Config(c)) => {
                    let interval_changed = c.interval_minutes != config.interval_minutes;
                    config = c;
                    mtime = Config::modified();
                    // A new interval restarts the wait; anything else only needs the lighting
                    // updated, which spares the battery reading (and the settings page a redraw
                    // while a colour is being picked).
                    if interval_changed || last.is_none() {
                        break;
                    }
                    relight(
                        &config,
                        &last,
                        previewing,
                        last_percent,
                        &mut dock_light,
                        &mut mouse_light,
                    );
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }
}

/// Switches off the lighting Halo Dock controls: before the computer sleeps (the mouse keeps
/// power and would stay lit) and when the app quits. Not stored, and the flash already holds
/// "off", so the devices stay dark until Halo Dock lights them again.
fn lights_off(config: &Config, last: Option<&Reading>) {
    let Ok(Some(mut dock)) = transport::open_dock() else {
        return;
    };
    let io = dock.io.as_mut();
    if config.dock_light_sync {
        let _ = lighting::dock_off(io, false);
    }
    if config.mouse_light.enabled {
        let pid = match last {
            Some(Reading::Mouse { pid, .. }) => *pid,
            _ => None,
        };
        let _ = lighting::mouse_off(io, device::zones(pid), false);
    }
}

/// Brings the dock's light ring and the mouse lighting in line with the settings for `reading`.
/// `last_percent` is the last level read, for the dock's battery colour while the mouse is
/// asleep or off.
fn apply_lighting(
    io: &mut dyn transport::Transport,
    config: &Config,
    reading: &Reading,
    previewing: Option<u8>,
    last_percent: Option<u8>,
    dock_light: &mut Tracker<DockTarget>,
    mouse_light: &mut Tracker<MouseTarget>,
) {
    let percent = match reading {
        Reading::Mouse { percent, .. } => Some(*percent),
        _ => last_percent,
    };
    dock_light.update(
        lighting::dock_target(config, percent, previewing),
        |t, off| Ok((!off || lighting::dock_off(io, true)?) && lighting::apply_dock(io, t)?),
    );
    match reading {
        Reading::Mouse {
            pid,
            percent,
            charging,
            ..
        } => {
            let zones = device::zones(*pid);
            mouse_light.update(
                lighting::mouse_target(config, *percent, *charging),
                |t, off| {
                    Ok((!off || lighting::mouse_off(io, zones, true)?)
                        && lighting::apply_mouse(io, t, zones)?)
                },
            );
        }
        _ => mouse_light.forget(),
    }
}

/// `halodock --once`: print one reading and exit. Handy for bug reports.
fn print_once() -> i32 {
    match device::read() {
        Ok((
            Reading::Mouse {
                dock,
                mouse,
                percent,
                raw,
                charging,
                ..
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
