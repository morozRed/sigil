//! The modifier keys while another app is in front.
//!
//! The panel never activates Sigil, so AppKit sends flagsChanged to the app in front and the
//! panel's own window never hears ⌘ go down. A global monitor sees those events. It needs no
//! permission for flagsChanged, only for key presses.

/// The modifier keys that are down.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub cmd: bool,
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
}

/// A global flagsChanged monitor. Dropping it removes the monitor.
pub struct ModifierMonitor {
    #[cfg(target_os = "macos")]
    token: objc2::rc::Retained<objc2::runtime::AnyObject>,
}

#[cfg(target_os = "macos")]
impl ModifierMonitor {
    /// Calls `changed` on the main thread every time the modifiers change in another app.
    pub fn start(changed: impl Fn(Modifiers) + 'static) -> Option<ModifierMonitor> {
        use objc2_app_kit::{NSEvent, NSEventMask, NSEventModifierFlags as Flags};

        let handler = block2::RcBlock::new(move |event: std::ptr::NonNull<NSEvent>| {
            // SAFETY: AppKit passes a live event for the length of the call.
            let flags = unsafe { event.as_ref() }.modifierFlags();
            changed(Modifiers {
                cmd: flags.contains(Flags::Command),
                shift: flags.contains(Flags::Shift),
                alt: flags.contains(Flags::Option),
                ctrl: flags.contains(Flags::Control),
            });
        });
        let token = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(
            NSEventMask::FlagsChanged,
            &handler,
        )?;
        Some(ModifierMonitor { token })
    }
}

#[cfg(target_os = "macos")]
impl Drop for ModifierMonitor {
    fn drop(&mut self) {
        // SAFETY: the token came from addGlobalMonitorForEventsMatchingMask.
        unsafe { objc2_app_kit::NSEvent::removeMonitor(&self.token) };
    }
}

#[cfg(not(target_os = "macos"))]
impl ModifierMonitor {
    pub fn start(_changed: impl Fn(Modifiers) + 'static) -> Option<ModifierMonitor> {
        None
    }
}
