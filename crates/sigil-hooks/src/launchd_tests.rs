use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::process::Command;

use sigil_core::Config;

use super::*;
use crate::catchup::armed;
use crate::hook::Hooks;

const BUNDLE: &str = "io.github.morozred.sigil-notes";

#[derive(Default)]
struct Fake {
    loaded: RefCell<BTreeSet<String>>,
    calls: RefCell<Vec<String>>,
    reject_bootout: Cell<bool>,
}

impl Launchctl for Fake {
    fn loaded(&self, label: &str) -> bool {
        self.loaded.borrow().contains(label)
    }

    fn bootstrap(&self, plist: &Path) -> Result<(), String> {
        let label = plist.file_stem().unwrap().to_string_lossy().into_owned();
        self.calls.borrow_mut().push(format!("bootstrap {label}"));
        self.loaded.borrow_mut().insert(label);
        Ok(())
    }

    fn bootout(&self, label: &str) -> Result<(), String> {
        self.calls.borrow_mut().push(format!("bootout {label}"));
        if self.reject_bootout.get() {
            return Err("bootout rejected".to_owned());
        }
        self.loaded.borrow_mut().remove(label);
        Ok(())
    }
}

struct Setup {
    home: tempfile::TempDir,
    agents: PathBuf,
    paths: Paths,
}

fn setup() -> Setup {
    let home = tempfile::tempdir().unwrap();
    let paths = Paths::new(home.path().to_owned(), &Config::default());
    paths.ensure().unwrap();
    std::fs::create_dir_all(paths.hooks()).unwrap();
    let agents = home.path().join("LaunchAgents");
    Setup {
        home,
        agents,
        paths,
    }
}

impl Setup {
    fn hook(&self, id: &str, trigger: &str) {
        let yaml = format!("title: {id}\ntrigger: {trigger}\nsteps:\n  - notify: {{title: hi}}\n");
        std::fs::write(self.paths.hooks().join(format!("{id}.yaml")), yaml).unwrap();
    }

    fn sync(&self, exe: &str, launchd: &Fake) -> SyncReport {
        self.sync_with(exe, Some(launchd))
    }

    fn sync_with(&self, exe: &str, launchd: Option<&dyn Launchctl>) -> SyncReport {
        let agents = Agents {
            dir: &self.agents,
            bundle_id: BUNDLE,
            executable: Path::new(exe),
            sigil_home: Some(self.home.path().as_os_str()),
        };
        let hooks = Hooks::load(&self.paths.hooks());
        sync(
            &self.paths,
            &hooks,
            &agents,
            launchd,
            "2026-11-10T10:00:00Z".parse().unwrap(),
        )
    }

    fn plists(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&self.agents)
            .map(|dir| {
                dir.flatten()
                    .map(|entry| entry.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    fn job(&self, id: &str) -> String {
        label(
            BUNDLE,
            Some(self.home.path().as_os_str()),
            &id.parse().unwrap(),
        )
    }
}

const WEEKDAYS: &str = "{schedule: {weekdays: [mon, tue, wed, thu, fri], at: \"08:30\"}}";
const DAILY: &str = "{schedule: {at: \"21:05\"}}";

fn json_of(plist: &Path) -> serde_json::Value {
    let out = Command::new("/usr/bin/plutil")
        .args(["-convert", "json", "-o", "-"])
        .arg(plist)
        .output()
        .expect("plutil runs");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn plist_round_trips_through_plutil() {
    let setup = setup();
    setup.hook("standup", WEEKDAYS);
    setup.hook("night", DAILY);
    setup.sync(
        "/Applications/Sigil Notes.app/Contents/MacOS/sigil",
        &Fake::default(),
    );

    let standup = setup.agents.join(format!("{}.plist", setup.job("standup")));
    let lint = Command::new("/usr/bin/plutil")
        .arg("-lint")
        .arg(&standup)
        .output()
        .unwrap();
    assert!(
        lint.status.success(),
        "{}",
        String::from_utf8_lossy(&lint.stdout)
    );
    let json = json_of(&standup);
    assert_eq!(json["Label"], setup.job("standup"));
    assert_eq!(json["RunAtLoad"], true);
    assert_eq!(
        json["ProgramArguments"],
        serde_json::json!([
            "/Applications/Sigil Notes.app/Contents/MacOS/sigil",
            "hooks",
            "tick",
            "standup"
        ])
    );
    let days: Vec<i64> = json["StartCalendarInterval"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            assert_eq!(
                (entry["Hour"].as_i64(), entry["Minute"].as_i64()),
                (Some(8), Some(30))
            );
            entry["Weekday"].as_i64().unwrap()
        })
        .collect();
    assert_eq!(days, [1, 2, 3, 4, 5], "Monday is 1");
    assert_eq!(
        json["EnvironmentVariables"]["SIGIL_HOME"],
        setup.home.path().to_str().unwrap()
    );

    let night = json_of(&setup.agents.join(format!("{}.plist", setup.job("night"))));
    assert_eq!(
        night["StartCalendarInterval"],
        serde_json::json!({"Hour": 21, "Minute": 5}),
        "every day is one entry with no Weekday"
    );
}

#[test]
fn a_fifo_in_place_of_a_plist_does_not_block_sync() {
    let setup = setup();
    setup.hook("standup", WEEKDAYS);
    let job = setup.job("standup");
    std::fs::create_dir_all(&setup.agents).unwrap();
    let path = setup.agents.join(format!("{job}.plist"));
    assert!(
        Command::new("mkfifo")
            .arg(&path)
            .status()
            .unwrap()
            .success()
    );

    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let report = setup.sync("/x/sigil", &Fake::default());
        send.send((report, path.is_file())).unwrap();
    });
    let (report, regular) = receive.recv_timeout(Duration::from_secs(3)).unwrap();
    assert!(report.is_clean(), "{report:?}");
    assert_eq!(report.written, [job]);
    assert!(regular);
}

#[test]
fn sunday_is_seven() {
    let setup = setup();
    setup.hook("weekly", "{schedule: {weekdays: [sun], at: \"09:00\"}}");
    setup.sync("/x/sigil", &Fake::default());

    let json = json_of(&setup.agents.join(format!("{}.plist", setup.job("weekly"))));

    assert_eq!(json["StartCalendarInterval"][0]["Weekday"], 7);
}

#[test]
fn sync_twice_changes_nothing() {
    let setup = setup();
    setup.hook("standup", WEEKDAYS);
    setup.hook("by-hand", "manual");
    let launchd = Fake::default();

    let first = setup.sync("/x/sigil", &launchd);
    let second = setup.sync("/x/sigil", &launchd);

    assert_eq!(first.written, [setup.job("standup")]);
    assert_eq!(second.unchanged, [setup.job("standup")]);
    assert!(second.written.is_empty() && second.removed.is_empty());
    assert_eq!(
        *launchd.calls.borrow(),
        [format!("bootstrap {}", setup.job("standup"))]
    );
    assert_eq!(
        setup.plists(),
        [format!("{}.plist", setup.job("standup"))],
        "manual hooks get no job"
    );
}

#[test]
fn sync_removes_deleted_hook_label() {
    let setup = setup();
    setup.hook("standup", WEEKDAYS);
    setup.hook("night", DAILY);
    let launchd = Fake::default();
    setup.sync("/x/sigil", &launchd);
    std::fs::remove_file(setup.paths.hooks().join("night.yaml")).unwrap();

    let report = setup.sync("/x/sigil", &launchd);

    assert_eq!(report.removed, [setup.job("night")]);
    assert_eq!(setup.plists(), [format!("{}.plist", setup.job("standup"))]);
    assert!(launchd.loaded.borrow().contains(&setup.job("standup")));
    assert!(!launchd.loaded.borrow().contains(&setup.job("night")));
    assert_eq!(armed(&setup.paths, &"night".parse().unwrap()), None);
    assert!(armed(&setup.paths, &"standup".parse().unwrap()).is_some());
}

#[test]
fn disabling_a_hook_removes_its_job() {
    let setup = setup();
    setup.hook("standup", WEEKDAYS);
    let launchd = Fake::default();
    setup.sync("/x/sigil", &launchd);
    let path = setup.paths.hooks().join("standup.yaml");
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, format!("enabled: false\n{text}")).unwrap();

    setup.sync("/x/sigil", &launchd);

    assert!(setup.plists().is_empty());
    assert!(launchd.loaded.borrow().is_empty());
}

#[test]
fn a_discarded_duplicate_does_not_keep_a_disabled_hook_loaded() {
    let setup = setup();
    setup.hook("standup", DAILY);
    let launchd = Fake::default();
    let label = setup.job("standup");
    assert!(setup.sync("/x/sigil", &launchd).is_clean());
    let agents = Agents {
        dir: &setup.agents,
        bundle_id: BUNDLE,
        executable: Path::new("/x/sigil"),
        sigil_home: Some(setup.home.path().as_os_str()),
    };
    let canonical = setup.paths.hooks().join("standup.yaml");
    let source = std::fs::read_to_string(&canonical).unwrap();
    std::fs::write(&canonical, format!("enabled: false\n{source}")).unwrap();
    let mut hooks = Hooks::load(&setup.paths.hooks());
    hooks.errors.push(crate::LoadError::duplicate(
        canonical.with_extension("YAML"),
        &canonical,
    ));

    let report = sync(
        &setup.paths,
        &hooks,
        &agents,
        Some(&launchd),
        "2026-11-10T10:00:00Z".parse().unwrap(),
    );

    assert_eq!(report.removed, [label]);
    assert!(launchd.loaded.borrow().is_empty());
}

#[test]
fn a_moved_bundle_rewrites_the_plist_and_reloads_the_job() {
    let setup = setup();
    setup.hook("standup", WEEKDAYS);
    let launchd = Fake::default();
    setup.sync("/old/Sigil Notes.app/Contents/MacOS/sigil", &launchd);

    let report = setup.sync("/new/Sigil Notes.app/Contents/MacOS/sigil", &launchd);

    assert_eq!(report.written.len(), 1);
    let json = json_of(&setup.agents.join(format!("{}.plist", setup.job("standup"))));
    assert_eq!(
        json["ProgramArguments"][0],
        "/new/Sigil Notes.app/Contents/MacOS/sigil"
    );
    let calls = launchd.calls.borrow();
    assert_eq!(
        calls[1..],
        [
            format!("bootout {}", setup.job("standup")),
            format!("bootstrap {}", setup.job("standup"))
        ]
    );
}

#[test]
fn a_failed_bootout_leaves_the_change_for_the_next_sync() {
    let setup = setup();
    setup.hook("standup", DAILY);
    let launchd = Fake::default();
    let label = setup.job("standup");
    let plist = setup.agents.join(format!("{label}.plist"));
    assert!(setup.sync("/old/sigil", &launchd).is_clean());

    launchd.reject_bootout.set(true);
    assert!(!setup.sync("/new/sigil", &launchd).is_clean());
    assert_eq!(json_of(&plist)["ProgramArguments"][0], "/old/sigil");

    launchd.reject_bootout.set(false);
    let retry = setup.sync("/new/sigil", &launchd);
    assert!(retry.is_clean());
    assert_eq!(retry.written, std::slice::from_ref(&label));
    assert_eq!(json_of(&plist)["ProgramArguments"][0], "/new/sigil");
    assert_eq!(
        launchd.calls.borrow()[1..],
        [
            format!("bootout {label}"),
            format!("bootout {label}"),
            format!("bootstrap {label}")
        ]
    );
}

#[test]
fn live_sync_applies_changes_left_by_no_load() {
    let setup = setup();
    setup.hook("standup", DAILY);
    setup.hook("night", DAILY);
    let launchd = Fake::default();
    assert!(setup.sync("/old/sigil", &launchd).is_clean());
    launchd.calls.borrow_mut().clear();

    std::fs::remove_file(setup.paths.hooks().join("night.yaml")).unwrap();
    let dry = setup.sync_with("/new/sigil", None);
    assert!(dry.is_clean());
    assert_eq!(dry.removed, [setup.job("night")]);
    assert_eq!(dry.written, [setup.job("standup")]);
    assert!(launchd.calls.borrow().is_empty());

    launchd.reject_bootout.set(true);
    assert!(!setup.sync("/new/sigil", &launchd).is_clean());
    launchd.calls.borrow_mut().clear();
    launchd.reject_bootout.set(false);
    assert!(setup.sync("/new/sigil", &launchd).is_clean());
    assert_eq!(
        *launchd.calls.borrow(),
        [
            format!("bootout {}", setup.job("night")),
            format!("bootout {}", setup.job("standup")),
            format!("bootstrap {}", setup.job("standup"))
        ]
    );
    launchd.calls.borrow_mut().clear();
    assert!(setup.sync("/new/sigil", &launchd).is_clean());
    assert!(launchd.calls.borrow().is_empty());
}

#[test]
fn a_no_load_sync_in_another_agents_folder_does_not_reload_the_real_job() {
    let mut setup = setup();
    setup.hook("standup", DAILY);
    let launchd = Fake::default();
    assert!(setup.sync("/old/sigil", &launchd).is_clean());
    launchd.calls.borrow_mut().clear();

    let real = std::mem::replace(&mut setup.agents, setup.home.path().join("preview"));
    assert!(setup.sync_with("/preview/sigil", None).is_clean());
    setup.agents = real;

    assert!(setup.sync("/old/sigil", &launchd).is_clean());
    assert!(launchd.calls.borrow().is_empty());
}

#[test]
fn no_load_and_live_sync_share_pending_changes_through_an_agents_folder_alias() {
    let mut setup = setup();
    setup.hook("standup", DAILY);
    let launchd = Fake::default();
    assert!(setup.sync("/old/sigil", &launchd).is_clean());
    launchd.calls.borrow_mut().clear();

    let alias = setup.home.path().join("alias");
    std::os::unix::fs::symlink(&setup.agents, &alias).unwrap();
    let real = std::mem::replace(&mut setup.agents, alias);
    assert!(setup.sync_with("/new/sigil", None).is_clean());
    setup.agents = real;

    assert!(setup.sync("/new/sigil", &launchd).is_clean());
    let label = setup.job("standup");
    assert_eq!(
        *launchd.calls.borrow(),
        [format!("bootout {label}"), format!("bootstrap {label}")]
    );
}

#[test]
fn a_half_edited_hook_keeps_its_job_and_an_unreadable_folder_changes_nothing() {
    let setup = setup();
    setup.hook("standup", WEEKDAYS);
    let launchd = Fake::default();
    setup.sync("/x/sigil", &launchd);
    std::fs::write(setup.paths.hooks().join("standup.yaml"), "title: [unclosed").unwrap();

    let report = setup.sync("/x/sigil", &launchd);

    assert!(report.removed.is_empty());
    assert_eq!(setup.plists().len(), 1);

    std::fs::remove_dir_all(setup.paths.hooks()).unwrap();
    std::fs::write(setup.paths.hooks(), "a file where the folder was").unwrap();
    let report = setup.sync("/x/sigil", &launchd);
    assert!(!report.is_clean() && report.removed.is_empty());
    assert_eq!(setup.plists().len(), 1);
}

#[test]
fn another_bundles_jobs_and_unrelated_plists_are_left_alone() {
    let setup = setup();
    setup.hook("standup", WEEKDAYS);
    std::fs::create_dir_all(&setup.agents).unwrap();
    for name in [
        format!("{BUNDLE}-lane.hook.standup.plist"),
        format!("{BUNDLE}.plist"),
        "com.example.other.plist".to_owned(),
    ] {
        std::fs::write(setup.agents.join(name), "x").unwrap();
    }

    setup.sync("/x/sigil", &Fake::default());

    assert_eq!(
        setup.plists().len(),
        4,
        "only this bundle's standup job was added"
    );
}

#[test]
fn an_unwritable_agents_folder_fails_that_job_and_not_the_others() {
    let setup = setup();
    setup.hook("standup", WEEKDAYS);
    setup.hook("night", DAILY);
    std::fs::write(&setup.agents, "a file where the folder should be").unwrap();

    let report = setup.sync("/x/sigil", &Fake::default());

    assert_eq!(report.failed.len(), 2, "{report:?}");
    assert!(report.written.is_empty());
}

#[test]
fn removing_a_hook_never_touches_a_foreign_plist_or_a_lane_bundles_label() {
    let setup = setup();
    setup.hook("standup", WEEKDAYS);
    setup.hook("eod", DAILY);
    let fake = Fake::default();
    setup.sync("/x/sigil", &fake);
    let lane = format!("{BUNDLE}.swarm.hook.eod");
    let foreign = [
        "com.example.other".to_owned(),
        BUNDLE.to_owned(),
        lane.clone(),
    ];
    for label in &foreign {
        std::fs::write(setup.agents.join(format!("{label}.plist")), "not ours").unwrap();
        fake.loaded.borrow_mut().insert(label.clone());
    }
    std::fs::remove_file(setup.paths.hooks().join("eod.yaml")).unwrap();

    let report = setup.sync("/x/sigil", &fake);

    assert_eq!(report.removed, [setup.job("eod")]);
    let left = setup.plists();
    for label in &foreign {
        assert!(
            left.contains(&format!("{label}.plist")),
            "{label}: {left:?}"
        );
        assert!(
            fake.loaded.borrow().contains(label),
            "{label} was booted out"
        );
    }
    assert!(
        !fake
            .calls
            .borrow()
            .iter()
            .any(|call| call.contains("swarm"))
    );
}

fn dead_pid() -> u32 {
    let mut child = Command::new("true").spawn().unwrap();
    let pid = child.id();
    child.wait().unwrap();
    pid
}

#[test]
fn a_temp_file_from_a_killed_plist_write_is_swept_and_a_stranger_temp_file_is_not() {
    let setup = setup();
    setup.hook("standup", WEEKDAYS);
    std::fs::create_dir_all(&setup.agents).unwrap();
    let dead = dead_pid();
    let stray = setup
        .agents
        .join(format!(".{BUNDLE}.hook.standup.plist.{dead}-0.tmp"));
    let current = setup.agents.join(format!(".{BUNDLE}.hook.{dead}-3.tmp"));
    let writing = setup
        .agents
        .join(format!(".{BUNDLE}.hook.{}-9.tmp", std::process::id()));
    let login = setup.agents.join(format!(".{BUNDLE}.plist.{dead}-1.tmp"));
    let other = setup.agents.join(".com.example.other.plist.1-0.tmp");
    for file in [&stray, &current, &writing, &login, &other] {
        std::fs::write(file, "half a plist").unwrap();
    }

    setup.sync("/x/sigil", &Fake::default());

    assert!(!stray.exists());
    assert!(!current.exists());
    assert!(writing.exists(), "a live writer's temp file stays");
    assert!(
        login.exists(),
        "the login agent's own write is not this sync's"
    );
    assert!(other.exists());
}

#[test]
fn an_armed_temp_file_from_a_killed_write_is_swept() {
    let setup = setup();
    setup.hook("standup", WEEKDAYS);
    let dir = setup.paths.state.join("launchd");
    std::fs::create_dir_all(&dir).unwrap();
    let dead = dead_pid();
    let old = dir.join(format!(".standup.armed.{dead}-0.tmp"));
    let new = dir.join(format!(".armed.{dead}-4.tmp"));
    let writing = dir.join(format!(".armed.{}-5.tmp", std::process::id()));
    for file in [&old, &new, &writing] {
        std::fs::write(file, "2026-11-10T10:00:00Z").unwrap();
    }

    setup.sync("/x/sigil", &Fake::default());

    assert!(!old.exists() && !new.exists());
    assert!(writing.exists());
    assert!(armed(&setup.paths, &"standup".parse().unwrap()).is_some());
}

#[test]
fn a_hook_that_cannot_be_armed_still_gets_its_job_loaded() {
    let setup = setup();
    setup.hook("standup", WEEKDAYS);
    std::fs::write(
        setup.paths.state.join("launchd"),
        "a file where the folder should be",
    )
    .unwrap();
    let fake = Fake::default();

    let report = setup.sync("/x/sigil", &fake);

    assert_eq!(report.written, [setup.job("standup")]);
    assert!(fake.loaded.borrow().contains(&setup.job("standup")));
    assert_eq!(report.failed.len(), 1, "{report:?}");
    assert!(report.failed[0].1.contains("arming time"), "{report:?}");
    assert!(!report.is_clean());
}

fn sync_home(
    home: &Path,
    agents_dir: &Path,
    sigil_home: Option<&OsStr>,
    launchd: &Fake,
) -> SyncReport {
    let paths = Paths::new(home.to_owned(), &Config::default());
    paths.ensure().unwrap();
    std::fs::create_dir_all(paths.hooks()).unwrap();
    let agents = Agents {
        dir: agents_dir,
        bundle_id: BUNDLE,
        executable: Path::new("/x/sigil"),
        sigil_home,
    };
    let hooks = Hooks::load(&paths.hooks());
    sync(
        &paths,
        &hooks,
        &agents,
        Some(launchd),
        "2026-11-10T10:00:00Z".parse().unwrap(),
    )
}

fn hook_in(home: &Path, id: &str) {
    let hooks = home.join("hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    let yaml = format!("title: {id}\ntrigger: {DAILY}\nsteps:\n  - notify: {{title: hi}}\n");
    std::fs::write(hooks.join(format!("{id}.yaml")), yaml).unwrap();
}

#[test]
fn a_home_syncs_only_its_own_jobs_and_never_unschedules_another_homes() {
    let shared = tempfile::tempdir().unwrap();
    let agents = shared.path().join("LaunchAgents");
    let (a, b) = (shared.path().join("a"), shared.path().join("b"));
    let default = shared.path().join("default");
    let fake = Fake::default();
    hook_in(&a, "daily");
    hook_in(&a, "20261113.review");
    hook_in(&default, "20261113.review");

    let first = sync_home(&a, &agents, Some(a.as_os_str()), &fake);
    let second = sync_home(&default, &agents, None, &fake);
    assert!(
        first.is_clean() && second.is_clean(),
        "{first:?} {second:?}"
    );
    let before = fake.loaded.borrow().clone();
    assert_eq!(before.len(), 3, "{before:?}");

    let from_b = sync_home(&b, &agents, Some(b.as_os_str()), &fake);
    let from_default = sync_home(&default, &agents, None, &fake);
    std::fs::remove_file(default.join("hooks/20261113.review.yaml")).unwrap();
    let default_without = sync_home(&default, &agents, None, &fake);

    assert!(from_b.removed.is_empty() && from_default.removed.is_empty());
    assert_eq!(
        default_without.removed,
        [label(BUNDLE, None, &"20261113.review".parse().unwrap())],
        "the default home removes its own job and not a home whose id looks the same"
    );
    let left = fake.loaded.borrow().clone();
    assert_eq!(left.len(), 2, "{left:?}");
    assert!(left.contains(&label(
        BUNDLE,
        Some(a.as_os_str()),
        &"20261113.review".parse().unwrap()
    )));
    assert!(left.contains(&label(
        BUNDLE,
        Some(a.as_os_str()),
        &"daily".parse().unwrap()
    )));
}

#[test]
fn a_label_is_scoped_by_the_absolute_home_and_only_when_one_is_set() {
    let id: HookId = "daily".parse().unwrap();
    assert_eq!(label(BUNDLE, None, &id), format!("{BUNDLE}.hook.daily"));
    let a = label(BUNDLE, Some(OsStr::new("/tmp/a")), &id);
    let b = label(BUNDLE, Some(OsStr::new("/tmp/b")), &id);
    let scoped = a
        .strip_prefix(&format!("{BUNDLE}.hook."))
        .and_then(|rest| rest.strip_suffix(".daily"))
        .expect("scope sits between the prefix and the id");
    assert_eq!(scoped.len(), 8);
    assert!(scoped.bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert_ne!(a, b);
    assert_eq!(a, label(BUNDLE, Some(OsStr::new("/tmp/a")), &id));
}

#[test]
fn a_sync_gives_up_on_a_lock_another_holds() {
    let setup = setup();
    setup.hook("standup", WEEKDAYS);
    let held = take_lock(&lock_file(&setup.paths), Duration::from_secs(1)).unwrap();
    let began = Instant::now();

    let error = take_lock(&lock_file(&setup.paths), Duration::from_millis(150)).unwrap_err();
    let report = {
        let agents = Agents {
            dir: &setup.agents,
            bundle_id: BUNDLE,
            executable: Path::new("/x/sigil"),
            sigil_home: None,
        };
        let hooks = Hooks::load(&setup.paths.hooks());
        sync_within(
            &setup.paths,
            &hooks,
            &agents,
            Some(&Fake::default()),
            "2026-11-10T10:00:00Z".parse().unwrap(),
            Duration::from_millis(150),
        )
    };

    assert!(error.contains("gave up"), "{error}");
    assert!(
        !report.is_clean() && report.written.is_empty(),
        "{report:?}"
    );
    assert!(began.elapsed() < Duration::from_secs(3));
    drop(held);
    assert!(take_lock(&lock_file(&setup.paths), Duration::from_millis(150)).is_ok());
}

#[test]
fn the_default_lock_wait_is_a_few_seconds() {
    assert!(LOCK_WAIT >= Duration::from_secs(2) && LOCK_WAIT <= Duration::from_secs(10));
}

#[test]
fn a_hook_id_near_the_name_limit_gets_a_job_and_a_longer_one_a_clear_failure() {
    let setup = setup();
    let long = "z".repeat(200);
    let too_long = "y".repeat(235);
    setup.hook(&long, DAILY);
    setup.hook(&too_long, DAILY);

    let report = setup.sync("/x/sigil", &Fake::default());

    assert_eq!(report.written, [setup.job(&long)], "{report:?}");
    assert_eq!(report.failed.len(), 1, "{report:?}");
    assert_eq!(report.failed[0].0, setup.job(&too_long));
    assert!(report.failed[0].1.contains("too long"), "{report:?}");
    assert!(
        setup
            .plists()
            .iter()
            .all(|name| name.len() <= 255 && !name.ends_with(".tmp")),
        "{:?}",
        setup.plists()
    );
}

#[test]
fn plists_and_arming_times_are_world_readable_whatever_the_umask() {
    let me = std::env::current_exe().unwrap();
    let out = Command::new(me)
        .args(["--exact", "launchd::tests::umask_child", "--nocapture"])
        .env("SIGIL_UMASK_CHILD", "1")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && stdout.contains("umask_child ... ok"),
        "{stdout}{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Runs in a child of the test above, because the umask is the whole process's.
#[test]
fn umask_child() {
    use std::os::unix::fs::PermissionsExt;
    if std::env::var_os("SIGIL_UMASK_CHILD").is_none() {
        return;
    }
    let setup = setup();
    setup.hook("standup", WEEKDAYS);
    // SAFETY: umask has no preconditions.
    unsafe { libc::umask(0o077) };
    setup.sync("/x/sigil", &Fake::default());

    let plist = setup.agents.join(format!("{}.plist", setup.job("standup")));
    let armed = setup.paths.state.join("launchd/standup.armed");
    for file in [plist, armed] {
        let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o644, "{}", file.display());
    }
}

#[test]
fn six_syncs_at_once_load_each_job_once() {
    use std::sync::Mutex;

    struct Shared(Mutex<(BTreeSet<String>, Vec<String>)>);
    impl Launchctl for Shared {
        fn loaded(&self, label: &str) -> bool {
            let loaded = self.0.lock().unwrap().0.contains(label);
            std::thread::sleep(std::time::Duration::from_millis(5));
            loaded
        }

        fn bootstrap(&self, plist: &Path) -> Result<(), String> {
            let label = plist.file_stem().unwrap().to_string_lossy().into_owned();
            let mut state = self.0.lock().unwrap();
            state.1.push(format!("bootstrap {label}"));
            state.0.insert(label);
            Ok(())
        }

        fn bootout(&self, label: &str) -> Result<(), String> {
            self.0.lock().unwrap().1.push(format!("bootout {label}"));
            Ok(())
        }
    }

    let setup = setup();
    for id in ["a", "b", "c"] {
        setup.hook(id, DAILY);
    }
    let launchd = Shared(Mutex::default());
    let agents = Agents {
        dir: &setup.agents,
        bundle_id: BUNDLE,
        executable: Path::new("/x/sigil"),
        sigil_home: None,
    };
    let hooks = Hooks::load(&setup.paths.hooks());

    let start = std::sync::Barrier::new(6);
    std::thread::scope(|scope| {
        for _ in 0..6 {
            scope.spawn(|| {
                start.wait();
                let now = "2026-11-10T10:00:00Z".parse().unwrap();
                let report = sync(&setup.paths, &hooks, &agents, Some(&launchd), now);
                assert!(report.is_clean(), "{report:?}");
            });
        }
    });

    let calls = launchd.0.lock().unwrap().1.clone();
    assert_eq!(
        calls.len(),
        3,
        "one bootstrap per job and no bootout: {calls:?}"
    );
}

#[test]
fn a_lock_that_cannot_be_taken_fails_the_sync_and_changes_nothing() {
    let setup = setup();
    setup.hook("standup", WEEKDAYS);
    std::fs::create_dir_all(lock_file(&setup.paths)).unwrap();
    let fake = Fake::default();

    let report = setup.sync("/x/sigil", &fake);

    assert!(!report.is_clean(), "{report:?}");
    assert!(setup.plists().is_empty());
    assert!(fake.calls.borrow().is_empty());
}
