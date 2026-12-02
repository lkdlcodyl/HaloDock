//! The 90-byte feature-report protocol spoken by the mouse dock.
//!
//! Report layout:
//!
//! | byte  | meaning                                                  |
//! |-------|----------------------------------------------------------|
//! | 0     | status (0 = new command, 1 = busy, 2 = ok, 3 = failed, 4 = not supported / target offline, 5 = timeout) |
//! | 1     | transaction id; its top 3 bits pick the target, see below |
//! | 2..=3 | remaining packets (unused here)                          |
//! | 4     | protocol type (0)                                        |
//! | 5     | argument length                                          |
//! | 6     | command class                                            |
//! | 7     | command id                                               |
//! | 8..88 | arguments                                                |
//! | 88    | XOR of bytes 2..88                                       |
//! | 89    | reserved                                                 |
//!
//! Measured on a Mouse Dock Pro: transaction ids `0xE0..=0xFF` address the dock itself
//! (its serial, firmware and lighting), ids `0x00..=0x1F` address the paired mouse. With the
//! mouse switched off the `0x1F` target stops answering while the dock keeps answering.

use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::transport::Transport;
use crate::{Error, Result};

pub const REPORT_LEN: usize = 90;

/// Transaction id that targets the dock.
pub const TID_DOCK: u8 = 0xFF;
/// Transaction id that targets the mouse paired with the dock.
pub const TID_MOUSE: u8 = 0x1F;

const STATUS_BUSY: u8 = 0x01;
const STATUS_OK: u8 = 0x02;
const STATUS_NOT_SUPPORTED: u8 = 0x04;

const ARGS: usize = 8;
const CRC: usize = 88;

pub type Report = [u8; REPORT_LEN];

pub fn build(tid: u8, class: u8, id: u8, size: u8, args: &[u8]) -> Report {
    let mut r = [0u8; REPORT_LEN];
    r[1] = tid;
    r[5] = size;
    r[6] = class;
    r[7] = id;
    r[ARGS..ARGS + args.len()].copy_from_slice(args);
    r[CRC] = crc(&r);
    r
}

pub fn crc(r: &Report) -> u8 {
    r[2..CRC].iter().fold(0, |acc, b| acc ^ b)
}

#[derive(Debug, PartialEq, Eq)]
pub enum Reply {
    Ok(Report),
    /// The target did not answer: for the mouse this means it is off or out of range.
    Unavailable,
}

/// Sends one command and waits for its answer.
pub fn command(
    t: &mut dyn Transport,
    tid: u8,
    class: u8,
    id: u8,
    size: u8,
    args: &[u8],
) -> Result<Reply> {
    let req = build(tid, class, id, size, args);
    t.set_feature(&req)?;
    let deadline = Instant::now() + Duration::from_millis(1000);
    let mut wait = Duration::from_millis(25);
    loop {
        sleep(wait);
        wait = Duration::from_millis(15);
        let resp = t.get_feature()?;
        let ours = resp[1] == tid && resp[6] == class && resp[7] == id;
        if ours && resp[0] != STATUS_BUSY {
            return match resp[0] {
                STATUS_OK => Ok(Reply::Ok(resp)),
                STATUS_NOT_SUPPORTED => Ok(Reply::Unavailable),
                s => Err(Error(format!(
                    "command {class:02x}/{id:02x} failed with status {s:#04x}"
                ))),
            };
        }
        if Instant::now() > deadline {
            return Err(Error(format!("command {class:02x}/{id:02x} timed out")));
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slot {
    pub online: bool,
    pub pid: u16,
}

/// Command 0x00/0xBF: the dock's pairing slots. `None` if the dock does not support it.
pub fn paired_slots(t: &mut dyn Transport) -> Result<Option<Vec<Slot>>> {
    Ok(match command(t, TID_DOCK, 0x00, 0xBF, 0x50, &[])? {
        Reply::Ok(r) => Some(parse_slots(&r)),
        Reply::Unavailable => None,
    })
}

pub fn parse_slots(r: &Report) -> Vec<Slot> {
    let args = &r[ARGS..CRC];
    let count = args[0] as usize;
    args[1..]
        .as_chunks::<3>()
        .0
        .iter()
        .take(count)
        .map(|c| Slot {
            online: c[0] != 0,
            pid: u16::from_be_bytes([c[1], c[2]]),
        })
        .filter(|s| s.pid != 0xFFFF && s.pid != 0)
        .collect()
}

/// Command 0x07/0x80: battery level, 0..=255. `None` when the mouse is unreachable.
pub fn battery_raw(t: &mut dyn Transport) -> Result<Option<u8>> {
    Ok(match command(t, TID_MOUSE, 0x07, 0x80, 0x02, &[])? {
        Reply::Ok(r) => Some(r[ARGS + 1]),
        Reply::Unavailable => None,
    })
}

/// Command 0x07/0x84: charging flag. `None` when the mouse is unreachable.
pub fn charging(t: &mut dyn Transport) -> Result<Option<bool>> {
    Ok(match command(t, TID_MOUSE, 0x07, 0x84, 0x02, &[])? {
        Reply::Ok(r) => Some(r[ARGS + 1] == 1),
        Reply::Unavailable => None,
    })
}

pub fn raw_to_percent(raw: u8) -> u8 {
    ((raw as u32 * 100 + 127) / 255) as u8
}

/// Command 0x0F/0x02: static colour on the dock's light ring.
///
/// Sent with the "no store" flag, so the colour is not written to the dock's flash memory and
/// can be refreshed as often as needed; after a power cycle the dock shows its saved effect
/// until the next refresh. The dock applies the colour of the *previous* static command, so
/// it is sent twice.
///
/// The ring's own brightness is set to full first (command 0x0F/0x04, also not stored): the
/// dock keeps a saved brightness, and if Synapse left it at 0 the ring stays dark whatever
/// colour is sent. Dimming is done on the colour instead (see `Rgb::to_led`).
pub fn set_dock_color(t: &mut dyn Transport, rgb: [u8; 3]) -> Result<()> {
    // store=0, led=0, brightness
    if let Reply::Unavailable = command(t, TID_DOCK, 0x0F, 0x04, 0x03, &[0x00, 0x00, 0xFF])? {
        return Err(Error("dock rejected the brightness command".into()));
    }
    // store=0, led=0, effect=static(1), 0, 0, colour count=1, r, g, b
    let args = [0x00, 0x00, 0x01, 0x00, 0x00, 0x01, rgb[0], rgb[1], rgb[2]];
    for _ in 0..2 {
        if let Reply::Unavailable = command(t, TID_DOCK, 0x0F, 0x02, 0x09, &args)? {
            return Err(Error("dock rejected the lighting command".into()));
        }
    }
    Ok(())
}

/// Command 0x00/0x81: firmware version of the dock. Used to check that an interface talks
/// this protocol at all.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn dock_firmware(t: &mut dyn Transport) -> Result<Option<(u8, u8)>> {
    Ok(match command(t, TID_DOCK, 0x00, 0x81, 0x02, &[])? {
        Reply::Ok(r) => Some((r[ARGS], r[ARGS + 1])),
        Reply::Unavailable => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_battery_request() {
        let r = build(TID_MOUSE, 0x07, 0x80, 0x02, &[]);
        assert_eq!(&r[..8], &[0, 0x1F, 0, 0, 0, 0x02, 0x07, 0x80]);
        assert_eq!(r[CRC], 0x02 ^ 0x07 ^ 0x80);
    }

    #[test]
    fn parses_slots_from_real_reply() {
        // Captured from a Mouse Dock Pro with a Naga V3 Pro paired and switched on.
        let mut r = [0u8; REPORT_LEN];
        r[ARGS..ARGS + 7].copy_from_slice(&[0x02, 0x01, 0x00, 0xE8, 0x00, 0xFF, 0xFF]);
        assert_eq!(
            parse_slots(&r),
            vec![Slot {
                online: true,
                pid: 0x00E8
            }]
        );
    }

    #[test]
    fn converts_raw_level() {
        assert_eq!(raw_to_percent(255), 100);
        assert_eq!(raw_to_percent(0), 0);
        assert_eq!(raw_to_percent(128), 50);
    }

    struct Fake {
        replies: Vec<Report>,
    }

    impl Transport for Fake {
        fn set_feature(&mut self, _: &Report) -> Result<()> {
            Ok(())
        }
        fn get_feature(&mut self) -> Result<Report> {
            Ok(self.replies.remove(0))
        }
    }

    #[test]
    fn waits_out_busy_and_ignores_foreign_replies() {
        let mut busy = build(TID_MOUSE, 0x07, 0x80, 0x02, &[]);
        busy[0] = STATUS_BUSY;
        let foreign = build(0x3F, 0x00, 0x81, 0x02, &[]);
        let mut ok = build(TID_MOUSE, 0x07, 0x80, 0x02, &[0x00, 200]);
        ok[0] = STATUS_OK;
        let mut t = Fake {
            replies: vec![busy, foreign, ok],
        };
        assert_eq!(battery_raw(&mut t).unwrap(), Some(200));
    }

    #[test]
    fn offline_mouse_is_not_an_error() {
        let mut off = build(TID_MOUSE, 0x07, 0x80, 0x02, &[]);
        off[0] = STATUS_NOT_SUPPORTED;
        let mut t = Fake { replies: vec![off] };
        assert_eq!(battery_raw(&mut t).unwrap(), None);
    }
}
