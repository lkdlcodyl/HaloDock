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
    },
    Mouse {
        dock: &'static str,
        mouse: String,
        percent: u8,
        raw: u8,
        charging: bool,
    },
}

/// Mice that Razer lists as compatible with the Mouse Dock Pro and the Mouse Dock V2 Pro,
/// keyed by the product id the dock reports for them (the id of the mouse's own wireless
/// receiver). Ids come from openrazer and razer-battery-report; 0x00E8 was confirmed on a
/// real dock. A mouse that is not listed still works, it is only shown by its id.
const MICE: &[(u16, &str)] = &[
    (0x00E8, "Naga V3 Pro"),
    (0x00A8, "Naga V2 Pro"),
    (0x00AB, "Basilisk V3 Pro"),
    (0x00CD, "Basilisk V3 Pro 35K"),
    (0x00D7, "Basilisk V3 Pro 35K Phantom Green"),
    (0x00E3, "Basilisk V4 Pro"),
    (0x00B0, "Cobra Pro"),
    (0x00DB, "Cobra HyperSpeed"),
];

pub fn mouse_name(pid: u16) -> String {
    MICE.iter()
        .find(|(p, _)| *p == pid)
        .map(|(_, n)| n.to_string())
        .unwrap_or_else(|| format!("Mouse {pid:04X}"))
}

/// Opens the dock and reads the mouse state. Returns the open dock so the caller can also
/// change its lighting without enumerating the device again.
pub fn read() -> Result<(Reading, Option<Dock>)> {
    let Some(mut dock) = transport::open_dock()? else {
        return Ok((Reading::NoDock, None));
    };
    let io = dock.io.as_mut();

    // Docks that list their pairing slots tell us which mouse is there and whether it is on.
    // Without that list, ask the mouse directly and go by whether it answers.
    let slots = protocol::paired_slots(io)?;
    let mouse = |pid: Option<u16>| pid.map(mouse_name);
    let reading = match &slots {
        Some(s) if !s.iter().any(|s| s.online) => Reading::MouseOffline {
            dock: dock.name,
            mouse: mouse(s.first().map(|s| s.pid)),
        },
        _ => {
            let pid = slots
                .as_ref()
                .and_then(|s| s.iter().find(|s| s.online))
                .map(|s| s.pid);
            match protocol::battery_raw(io)? {
                None => Reading::MouseOffline {
                    dock: dock.name,
                    mouse: mouse(pid),
                },
                Some(raw) => Reading::Mouse {
                    dock: dock.name,
                    mouse: mouse(pid).unwrap_or_else(|| "Mouse".into()),
                    percent: protocol::raw_to_percent(raw),
                    raw,
                    charging: protocol::charging(io)?.unwrap_or(false),
                },
            }
        }
    };
    Ok((reading, Some(dock)))
}
