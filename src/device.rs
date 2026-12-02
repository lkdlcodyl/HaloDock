//! What the app knows about the dock and its mouse at one point in time.

use serde::Serialize;

use crate::Result;
use crate::protocol;
use crate::transport::{self, Dock};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Reading {
    /// No supported dock is plugged in.
    NoDock,
    /// The dock is there but no paired mouse is switched on.
    MouseOffline {
        dock: &'static str,
        mouse: Option<String>,
        zones: Vec<&'static str>,
    },
    Mouse {
        dock: &'static str,
        mouse: String,
        /// Lighting zones of this mouse (empty when unknown).
        zones: Vec<&'static str>,
        #[serde(skip)]
        pid: Option<u16>,
        percent: u8,
        raw: u8,
        charging: bool,
    },
}

/// A lighting zone: its name (used in the config and the settings page) and LED id.
pub type Zone = (&'static str, u8);

struct Mouse {
    pid: u16,
    name: &'static str,
    zones: &'static [Zone],
}

const SCROLL: Zone = ("scroll", 0x01);
const LOGO: Zone = ("logo", 0x04);

/// Mice that Razer lists as compatible with the Mouse Dock Pro and the Mouse Dock V2 Pro,
/// keyed by the product id the dock reports for them (the id of the mouse's own wireless
/// receiver). Ids come from openrazer and razer-battery-report; 0x00E8 was confirmed on a
/// real dock. A mouse that is not listed still works, it is only shown by its id.
///
/// Zones are listed only where they were checked on hardware; for the others the lighting
/// is set for all zones at once, which every one of them supports.
const MICE: &[Mouse] = &[
    Mouse {
        pid: 0x00E8,
        name: "Naga V3 Pro",
        zones: &[SCROLL, LOGO],
    },
    Mouse {
        pid: 0x00A8,
        name: "Naga V2 Pro",
        zones: &[],
    },
    Mouse {
        pid: 0x00AB,
        name: "Basilisk V3 Pro",
        zones: &[],
    },
    Mouse {
        pid: 0x00CD,
        name: "Basilisk V3 Pro 35K",
        zones: &[],
    },
    Mouse {
        pid: 0x00D7,
        name: "Basilisk V3 Pro 35K Phantom Green",
        zones: &[],
    },
    Mouse {
        pid: 0x00E3,
        name: "Basilisk V4 Pro",
        zones: &[],
    },
    Mouse {
        pid: 0x00B0,
        name: "Cobra Pro",
        zones: &[],
    },
    Mouse {
        pid: 0x00DB,
        name: "Cobra HyperSpeed",
        zones: &[],
    },
];

pub fn mouse_name(pid: u16) -> String {
    MICE.iter()
        .find(|m| m.pid == pid)
        .map(|m| m.name.to_string())
        .unwrap_or_else(|| format!("Mouse {pid:04X}"))
}

pub fn zones(pid: Option<u16>) -> &'static [Zone] {
    pid.and_then(|pid| MICE.iter().find(|m| m.pid == pid))
        .map_or(&[], |m| m.zones)
}

fn zone_names(pid: Option<u16>) -> Vec<&'static str> {
    zones(pid).iter().map(|z| z.0).collect()
}

/// Opens the dock and reads the mouse state. Returns the open dock so the caller can also
/// change the lighting without enumerating the device again.
pub fn read() -> Result<(Reading, Option<Dock>)> {
    let Some(mut dock) = transport::open_dock()? else {
        return Ok((Reading::NoDock, None));
    };
    let io = dock.io.as_mut();

    // Docks that list their pairing slots tell us which mouse is there and whether it is on.
    // Without that list, ask the mouse directly and go by whether it answers.
    let slots = protocol::paired_slots(io)?;
    let reading = match &slots {
        Some(s) if !s.iter().any(|s| s.online) => {
            let pid = s.first().map(|s| s.pid);
            Reading::MouseOffline {
                dock: dock.name,
                mouse: pid.map(mouse_name),
                zones: zone_names(pid),
            }
        }
        _ => {
            let pid = slots
                .as_ref()
                .and_then(|s| s.iter().find(|s| s.online))
                .map(|s| s.pid);
            match protocol::battery_raw(io)? {
                None => Reading::MouseOffline {
                    dock: dock.name,
                    mouse: pid.map(mouse_name),
                    zones: zone_names(pid),
                },
                Some(raw) => Reading::Mouse {
                    dock: dock.name,
                    mouse: pid.map(mouse_name).unwrap_or_else(|| "Mouse".into()),
                    zones: zone_names(pid),
                    pid,
                    percent: protocol::raw_to_percent(raw),
                    raw,
                    charging: protocol::charging(io)?.unwrap_or(false),
                },
            }
        }
    };
    Ok((reading, Some(dock)))
}
