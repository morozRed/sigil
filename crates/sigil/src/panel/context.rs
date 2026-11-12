//! Which app a line came from. It runs on the UI thread before the panel shows, so the panel
//! never reads itself.

use sigil_core::CaptureContext;
use sigil_mac::{FrontApp, frontmost};

pub fn capture() -> Option<CaptureContext> {
    stamp(frontmost(), std::process::id())
}

/// Sigil in front means the panel took focus, and a note stamped with Sigil would say nothing
/// about where the line came from.
fn stamp(front: Option<FrontApp>, own_pid: u32) -> Option<CaptureContext> {
    let app = front.filter(|app| app.pid != own_pid)?;
    Some(CaptureContext {
        app: app.name,
        bundle_id: app.bundle_id,
        ..CaptureContext::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn front(name: &str, pid: u32) -> Option<FrontApp> {
        Some(FrontApp {
            name: name.into(),
            bundle_id: format!("com.example.{name}"),
            pid,
        })
    }

    #[test]
    fn names_the_app_in_front() {
        let context = stamp(front("Safari", 10), 99).expect("a context");
        assert_eq!(context.app, "Safari");
        assert_eq!(context.bundle_id, "com.example.Safari");
        assert_eq!(
            (context.window_title, context.url, context.selection),
            (None, None, None)
        );
    }

    #[test]
    fn never_names_sigil_itself() {
        assert_eq!(stamp(front("Sigil", 99), 99), None);
    }

    #[test]
    fn no_front_app_is_no_context() {
        assert_eq!(stamp(None, 99), None);
    }

    #[test]
    #[ignore = "needs a logged-in GUI session"]
    fn reads_the_real_front_app() {
        let context = capture().expect("an app is in front of the test run");
        assert!(!context.app.is_empty(), "{context:?}");
    }
}
