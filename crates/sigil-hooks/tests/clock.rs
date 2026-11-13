//! One process and one test, because `SIGIL_NOW` is the whole process's.

use sigil_hooks::{catchup, overview};

#[test]
fn the_tab_and_the_tick_read_the_same_clock_under_the_same_sigil_now() {
    for text in [
        "2026-11-10T09:05:00+01:00",
        "2026-11-10T09:05:00Z",
        "2026-11-10T09:05:00+01:00[Europe/Madrid]",
        "2026-11-10T09:05",
        "2026-11-10",
    ] {
        // SAFETY: this binary has one test, so no other thread reads the environment.
        unsafe { std::env::set_var("SIGIL_NOW", text) };

        let tick = catchup::clock().unwrap_or_else(|why| panic!("{text}: {why}"));
        let tab = overview::clock();

        assert_eq!(tick, tab, "{text}");
    }
    unsafe { std::env::remove_var("SIGIL_NOW") };
    let real = catchup::clock().unwrap();
    assert!(real.timestamp().as_second() > 1_700_000_000);
}
