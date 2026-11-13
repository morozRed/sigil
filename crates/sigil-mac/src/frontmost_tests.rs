use super::*;

#[cfg(target_os = "macos")]
#[test]
#[ignore = "needs a logged-in GUI session"]
fn reads_some_app_on_macos() {
    let app = frontmost().expect("an app is in front");
    assert!(!app.name.is_empty(), "{app:?}");
    assert!(app.pid > 0, "{app:?}");
}

#[cfg(not(target_os = "macos"))]
#[test]
fn reads_no_app_off_macos() {
    assert_eq!(frontmost(), None);
}
