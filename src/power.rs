//! Tells the app when the computer is about to sleep and when it has woken up, so the lights
//! can be switched off for the night and restored as soon as the dock is back.

/// Calls `notify(true)` before the computer sleeps and `notify(false)` after it wakes. The
/// callback may run on any thread.
pub fn watch(notify: impl Fn(bool) + Send + Sync + 'static) {
    imp::watch(Box::new(notify));
}

type Notify = Box<dyn Fn(bool) + Send + Sync>;

#[cfg(target_os = "macos")]
mod imp {
    use super::Notify;
    use std::ptr::NonNull;
    use std::sync::Arc;

    use block2::RcBlock;
    use objc2_app_kit::{
        NSWorkspace, NSWorkspaceDidWakeNotification, NSWorkspaceWillSleepNotification,
    };
    use objc2_foundation::NSNotification;

    pub fn watch(notify: Notify) {
        let notify = Arc::new(notify);
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        for (name, sleeping) in unsafe {
            [
                (NSWorkspaceWillSleepNotification, true),
                (NSWorkspaceDidWakeNotification, false),
            ]
        } {
            let notify = notify.clone();
            let block = RcBlock::new(move |_: NonNull<NSNotification>| notify(sleeping));
            let observer = unsafe {
                center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block)
            };
            // Observers stay registered for the life of the app.
            std::mem::forget(observer);
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::Notify;
    use std::ffi::c_void;
    use std::sync::OnceLock;

    use windows_sys::Win32::System::Power::{
        DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, PowerRegisterSuspendResumeNotification,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DEVICE_NOTIFY_CALLBACK, PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND, PBT_APMSUSPEND,
    };

    static NOTIFY: OnceLock<Notify> = OnceLock::new();
    static mut PARAMS: DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS = DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
        Callback: Some(callback),
        Context: std::ptr::null_mut(),
    };

    unsafe extern "system" fn callback(_: *const c_void, kind: u32, _: *const c_void) -> u32 {
        if let Some(notify) = NOTIFY.get() {
            match kind {
                PBT_APMSUSPEND => notify(true),
                PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND => notify(false),
                _ => {}
            }
        }
        0
    }

    pub fn watch(notify: Notify) {
        if NOTIFY.set(notify).is_err() {
            return;
        }
        let mut handle = std::ptr::null_mut();
        // The parameters must outlive the registration, which lasts as long as the app.
        unsafe {
            PowerRegisterSuspendResumeNotification(
                DEVICE_NOTIFY_CALLBACK,
                (&raw mut PARAMS).cast(),
                &mut handle,
            );
        }
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
mod imp {
    pub fn watch(_: super::Notify) {}
}
