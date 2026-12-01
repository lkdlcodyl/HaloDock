//! The settings window: a native window hosting the system web view (WKWebView on macOS,
//! WebView2 on Windows) with `settings.html`. It exists only while open, so the app costs
//! nothing extra the rest of the time.

use serde::Deserialize;
use serde_json::{Value, json};
use tao::dpi::LogicalSize;
use tao::event_loop::{EventLoopProxy, EventLoopWindowTarget};
use tao::window::{Window, WindowBuilder, WindowId};
use wry::{WebView, WebViewBuilder};

use crate::color;
use crate::config::Config;
use crate::i18n;

const PAGE: &str = include_str!("settings.html");

/// Messages the page sends (see `send(...)` in settings.html).
#[derive(Debug, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Message {
    Ready,
    Config {
        config: Config,
    },
    Autostart {
        on: bool,
    },
    /// Show the colour for this level on the dock; `None` ends the preview.
    Preview {
        percent: Option<u8>,
    },
    Refresh,
}

pub struct SettingsWindow {
    window: Window,
    webview: WebView,
}

impl SettingsWindow {
    pub fn open<T: 'static + Send>(
        target: &EventLoopWindowTarget<T>,
        proxy: EventLoopProxy<T>,
        wrap: fn(String) -> T,
    ) -> wry::Result<Self> {
        let window = WindowBuilder::new()
            .with_title(i18n::settings_title())
            .with_inner_size(LogicalSize::new(560.0, 760.0))
            .with_min_inner_size(LogicalSize::new(460.0, 520.0))
            .build(target)
            .map_err(|e| wry::Error::Io(std::io::Error::other(e.to_string())))?;
        let webview = WebViewBuilder::new()
            .with_html(PAGE)
            .with_ipc_handler(move |req| {
                let _ = proxy.send_event(wrap(req.into_body()));
            })
            .build(&window)?;
        window.set_focus();
        Ok(Self { window, webview })
    }

    pub fn id(&self) -> WindowId {
        self.window.id()
    }

    pub fn focus(&self) {
        self.window.set_visible(true);
        self.window.set_focus();
    }

    fn call(&self, func: &str, arg: &Value) {
        let _ = self
            .webview
            .evaluate_script(&format!("window.dockbat && window.dockbat.{func}({arg})"));
    }

    /// Sends everything the page needs to draw itself.
    pub fn send_state(&self, config: &Config, autostart: bool) {
        let presets: Vec<Value> = color::PRESETS
            .iter()
            .map(|p| json!({ "id": p.id, "stops": p.stops }))
            .collect();
        let lang = match i18n::lang() {
            i18n::Lang::Zh => "zh",
            i18n::Lang::En => "en",
        };
        self.call(
            "state",
            &json!({
                "config": config,
                "presets": presets,
                "autostart": autostart,
                "lang": lang,
                "version": env!("CARGO_PKG_VERSION"),
            }),
        );
    }

    pub fn send_reading(&self, reading: &Value) {
        self.call("reading", reading);
    }

    pub fn send_autostart(&self, on: bool) {
        self.call("autostart", &json!(on));
    }
}
