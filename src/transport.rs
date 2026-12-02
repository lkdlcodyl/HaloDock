//! Platform layer: deliver a 90-byte feature report to the dock and read the answer.

use crate::protocol::{REPORT_LEN, Report};
use crate::{Error, Result};

pub const RAZER_VID: u16 = 0x1532;

/// Supported docks: USB product id and display name.
pub const DOCKS: &[(u16, &str)] = &[
    (0x00A4, "Mouse Dock Pro"),
    // Product id from openrazer; expected to speak the same protocol, not tested on hardware.
    (0x00F1, "Mouse Dock V2 Pro"),
];

pub trait Transport {
    fn set_feature(&mut self, report: &Report) -> Result<()>;
    fn get_feature(&mut self) -> Result<Report>;
}

pub struct Dock {
    pub name: &'static str,
    pub io: Box<dyn Transport>,
}

/// Opens the first supported dock found. `Ok(None)` means none is plugged in.
pub fn open_dock() -> Result<Option<Dock>> {
    let mut last_err = None;
    for &(pid, name) in DOCKS {
        match imp::open(pid) {
            Ok(Some(io)) => return Ok(Some(Dock { name, io })),
            Ok(None) => {}
            Err(e) => last_err = Some(e),
        }
    }
    last_err.map_or(Ok(None), Err)
}

#[cfg(target_os = "macos")]
mod imp {
    use super::*;
    use std::ffi::c_void;

    unsafe extern "C" {
        fn halodock_usb_open(vid: u16, pid: u16) -> *mut c_void;
        fn halodock_usb_set_feature(h: *mut c_void, buf: *const u8, len: u16) -> i32;
        fn halodock_usb_get_feature(h: *mut c_void, buf: *mut u8, len: u16) -> i32;
        fn halodock_usb_close(h: *mut c_void);
    }

    struct UsbDock(*mut c_void);

    impl Drop for UsbDock {
        fn drop(&mut self) {
            unsafe { halodock_usb_close(self.0) }
        }
    }

    fn check(op: &str, code: i32) -> Result<()> {
        if code == 0 {
            Ok(())
        } else {
            Err(Error(format!(
                "{op} failed (IOReturn {:#010x})",
                code as u32
            )))
        }
    }

    impl Transport for UsbDock {
        fn set_feature(&mut self, report: &Report) -> Result<()> {
            check("SET_REPORT", unsafe {
                halodock_usb_set_feature(self.0, report.as_ptr(), REPORT_LEN as u16)
            })
        }

        fn get_feature(&mut self) -> Result<Report> {
            let mut buf = [0u8; REPORT_LEN];
            check("GET_REPORT", unsafe {
                halodock_usb_get_feature(self.0, buf.as_mut_ptr(), REPORT_LEN as u16)
            })?;
            Ok(buf)
        }
    }

    pub fn open(pid: u16) -> Result<Option<Box<dyn Transport>>> {
        let h = unsafe { halodock_usb_open(RAZER_VID, pid) };
        Ok(if h.is_null() {
            None
        } else {
            Some(Box::new(UsbDock(h)))
        })
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use crate::protocol;
    use hidapi::{HidApi, HidDevice};

    /// Windows exposes each HID top-level collection separately and only the one with a
    /// 90-byte feature report accepts these commands; hidapi falls back to opening it without
    /// read/write access, which is enough for feature reports.
    struct HidDock(HidDevice);

    impl Transport for HidDock {
        fn set_feature(&mut self, report: &Report) -> Result<()> {
            let mut buf = [0u8; REPORT_LEN + 1]; // leading report id 0
            buf[1..].copy_from_slice(report);
            self.0
                .send_feature_report(&buf)
                .map_err(|e| Error(format!("HidD_SetFeature: {e}")))
        }

        fn get_feature(&mut self) -> Result<Report> {
            let mut buf = [0u8; REPORT_LEN + 1];
            let n = self
                .0
                .get_feature_report(&mut buf)
                .map_err(|e| Error(format!("HidD_GetFeature: {e}")))?;
            if n < REPORT_LEN {
                return Err(Error(format!("short feature report ({n} bytes)")));
            }
            let mut out = [0u8; REPORT_LEN];
            out.copy_from_slice(&buf[n - REPORT_LEN..n]);
            Ok(out)
        }
    }

    pub fn open(pid: u16) -> Result<Option<Box<dyn Transport>>> {
        let api = HidApi::new().map_err(|e| Error(format!("hidapi: {e}")))?;
        let mut candidates: Vec<_> = api
            .device_list()
            .filter(|d| d.vendor_id() == RAZER_VID && d.product_id() == pid)
            .collect();
        if candidates.is_empty() {
            return Ok(None);
        }
        // The mouse collection (usage page 1, usage 2) on interface 0 carries the feature report.
        candidates.sort_by_key(|d| {
            (
                d.interface_number() != 0,
                !(d.usage_page() == 1 && d.usage() == 2),
            )
        });
        let mut last_err = Error("no dock interface accepted the command".into());
        for info in candidates {
            let Ok(dev) = info.open_device(&api) else {
                continue;
            };
            let mut dock: Box<dyn Transport> = Box::new(HidDock(dev));
            match protocol::dock_firmware(dock.as_mut()) {
                Ok(Some(_)) => return Ok(Some(dock)),
                Ok(None) => {}
                Err(e) => last_err = e,
            }
        }
        Err(last_err)
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
mod imp {
    use super::*;

    pub fn open(_pid: u16) -> Result<Option<Box<dyn Transport>>> {
        Err(Error("this platform is not supported yet".into()))
    }
}
