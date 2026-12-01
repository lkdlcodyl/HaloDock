//! Tray strings in English and Simplified Chinese, chosen from the system locale.
//! The settings page carries its own strings (see settings.html).

use std::sync::OnceLock;

#[derive(Clone, Copy)]
pub enum Lang {
    En,
    Zh,
}

pub fn lang() -> Lang {
    static LANG: OnceLock<Lang> = OnceLock::new();
    *LANG.get_or_init(|| match sys_locale::get_locale() {
        Some(l) if l.to_lowercase().starts_with("zh") => Lang::Zh,
        _ => Lang::En,
    })
}

macro_rules! strings {
    ($($name:ident => $en:expr, $zh:expr;)*) => {
        $(pub fn $name() -> &'static str {
            match lang() { Lang::En => $en, Lang::Zh => $zh }
        })*
    };
}

strings! {
    no_dock => "Dock not connected", "未检测到底座";
    mouse_off => "off or out of range", "已关机或不在范围内";
    charging => "charging", "充电中";
    updated => "Updated", "更新于";
    error => "Error", "错误";
    refresh_now => "Refresh now", "立即刷新";
    dock_light => "Show battery on dock lighting", "底座灯光显示电量";
    settings => "Settings…", "设置…";
    settings_title => "DockBat Settings", "DockBat 设置";
    quit => "Quit DockBat", "退出 DockBat";
}
