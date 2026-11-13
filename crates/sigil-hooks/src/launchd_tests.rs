use std::cell::RefCell;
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
            Some(launchd),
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
    setup.hook("brief", WEEKDAYS);
    setup.hook("night", DAILY);
    setup.sync(
        "/Applications/Sigil Notes.app/Contents/MacOS/sigil",
        &Fake::default(),
    );

    let brief = setup.agents.join(format!("{BUNDLE}.hook.brief.plist"));
    let lint = Command::new("/usr/bin/plutil")
        .arg("-lint")
        .arg(&brief)
        .output()
        .unwrap();
    assert!(
        lint.status.success(),
        "{}",
        String::from_utf8_lossy(&lint.stdout)
    );
    let json = json_of(&brief);
    assert_eq!(json["Label"], format!("{BUNDLE}.hook.brief"));
    assert_eq!(json["RunAtLoad"], true);
    assert_eq!(
        json["ProgramArguments"],
        serde_json::json!([
            "/Applications/Sigil Notes.app/Contents/MacOS/sigil",
            "hooks",
            "tick",
            "brief"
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

    let night = json_of(&setup.agents.join(format!("{BUNDLE}.hook.night.plist")));
    assert_eq!(
        night["StartCalendarInterval"],
        serde_json::json!({"Hour": 21, "Minute": 5}),
        "every day is one entry with no Weekday"
    );
}

#[test]
fn sunday_is_seven() {
    let setup = setup();
    setup.hook("weekly", "{schedule: {weekdays: [sun], at: \"09:00\"}}");
    setup.sync("/x/sigil", &Fake::default());

    let json = json_of(&setup.agents.join(format!("{BUNDLE}.hook.weekly.plist")));

    assert_eq!(json["StartCalendarInterval"][0]["Weekday"], 7);
}

#[test]
fn sync_twice_changes_nothing() {
    let setup = setup();
    setup.hook("brief", WEEKDAYS);
    setup.hook("by-hand", "manual");
    let launchd = Fake::default();

    let first = setup.sync("/x/sigil", &launchd);
    let second = setup.sync("/x/sigil", &launchd);

    assert_eq!(first.written, [format!("{BUNDLE}.hook.brief")]);
    assert_eq!(second.unchanged, [format!("{BUNDLE}.hook.brief")]);
    assert!(second.written.is_empty() && second.removed.is_empty());
    assert_eq!(
        *launchd.calls.borrow(),
        [format!("bootstrap {BUNDLE}.hook.brief")]
    );
    assert_eq!(
        setup.plists(),
        [format!("{BUNDLE}.hook.brief.plist")],
        "manual hooks get no job"
    );
}

#[test]
fn sync_removes_deleted_hook_label() {
    let setup = setup();
    setup.hook("brief", WEEKDAYS);
    setup.hook("night", DAILY);
    let launchd = Fake::default();
    setup.sync("/x/sigil", &launchd);
    std::fs::remove_file(setup.paths.hooks().join("night.yaml")).unwrap();

    let report = setup.sync("/x/sigil", &launchd);

    assert_eq!(report.removed, [format!("{BUNDLE}.hook.night")]);
    assert_eq!(setup.plists(), [format!("{BUNDLE}.hook.brief.plist")]);
    assert!(
        launchd
            .loaded
            .borrow()
            .contains(&format!("{BUNDLE}.hook.brief"))
    );
    assert!(
        !launchd
            .loaded
            .borrow()
            .contains(&format!("{BUNDLE}.hook.night"))
    );
    assert_eq!(armed(&setup.paths, &"night".parse().unwrap()), None);
    assert!(armed(&setup.paths, &"brief".parse().unwrap()).is_some());
}

#[test]
fn disabling_a_hook_removes_its_job() {
    let setup = setup();
    setup.hook("brief", WEEKDAYS);
    let launchd = Fake::default();
    setup.sync("/x/sigil", &launchd);
    let path = setup.paths.hooks().join("brief.yaml");
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, format!("enabled: false\n{text}")).unwrap();

    setup.sync("/x/sigil", &launchd);

    assert!(setup.plists().is_empty());
    assert!(launchd.loaded.borrow().is_empty());
}

#[test]
fn a_moved_bundle_rewrites_the_plist_and_reloads_the_job() {
    let setup = setup();
    setup.hook("brief", WEEKDAYS);
    let launchd = Fake::default();
    setup.sync("/old/Sigil Notes.app/Contents/MacOS/sigil", &launchd);

    let report = setup.sync("/new/Sigil Notes.app/Contents/MacOS/sigil", &launchd);

    assert_eq!(report.written.len(), 1);
    let json = json_of(&setup.agents.join(format!("{BUNDLE}.hook.brief.plist")));
    assert_eq!(
        json["ProgramArguments"][0],
        "/new/Sigil Notes.app/Contents/MacOS/sigil"
    );
    let calls = launchd.calls.borrow();
    assert_eq!(
        calls[1..],
        [
            format!("bootout {BUNDLE}.hook.brief"),
            format!("bootstrap {BUNDLE}.hook.brief")
        ]
    );
}

#[test]
fn a_half_edited_hook_keeps_its_job_and_an_unreadable_folder_changes_nothing() {
    let setup = setup();
    setup.hook("brief", WEEKDAYS);
    let launchd = Fake::default();
    setup.sync("/x/sigil", &launchd);
    std::fs::write(setup.paths.hooks().join("brief.yaml"), "title: [unclosed").unwrap();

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
    setup.hook("brief", WEEKDAYS);
    std::fs::create_dir_all(&setup.agents).unwrap();
    for name in [
        format!("{BUNDLE}-lane.hook.brief.plist"),
        format!("{BUNDLE}.plist"),
        "com.example.other.plist".to_owned(),
    ] {
        std::fs::write(setup.agents.join(name), "x").unwrap();
    }

    setup.sync("/x/sigil", &Fake::default());

    assert_eq!(
        setup.plists().len(),
        4,
        "only this bundle's brief job was added"
    );
}

#[test]
fn an_unwritable_agents_folder_fails_that_job_and_not_the_others() {
    let setup = setup();
    setup.hook("brief", WEEKDAYS);
    setup.hook("night", DAILY);
    std::fs::write(&setup.agents, "a file where the folder should be").unwrap();

    let report = setup.sync("/x/sigil", &Fake::default());

    assert_eq!(report.failed.len(), 2, "{report:?}");
    assert!(report.written.is_empty());
}

#[test]
fn removing_a_hook_never_touches_a_foreign_plist_or_a_lane_bundles_label() {
    let setup = setup();
    setup.hook("brief", WEEKDAYS);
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

    assert_eq!(report.removed, [label(BUNDLE, &"eod".parse().unwrap())]);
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

#[test]
fn a_temp_file_from_a_killed_plist_write_is_swept_and_a_stranger_temp_file_is_not() {
    let setup = setup();
    setup.hook("brief", WEEKDAYS);
    std::fs::create_dir_all(&setup.agents).unwrap();
    let stray = setup
        .agents
        .join(format!(".{BUNDLE}.hook.brief.plist.4242-0.tmp"));
    let login = setup.agents.join(format!(".{BUNDLE}.plist.4242-1.tmp"));
    let other = setup.agents.join(".com.example.other.plist.1-0.tmp");
    for file in [&stray, &login, &other] {
        std::fs::write(file, "half a plist").unwrap();
    }

    setup.sync("/x/sigil", &Fake::default());

    assert!(!stray.exists());
    assert!(
        login.exists(),
        "the login agent's own write is not this sync's"
    );
    assert!(other.exists());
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
    setup.hook("brief", WEEKDAYS);
    std::fs::create_dir_all(lock_file(&setup.paths)).unwrap();
    let fake = Fake::default();

    let report = setup.sync("/x/sigil", &fake);

    assert!(!report.is_clean(), "{report:?}");
    assert!(setup.plists().is_empty());
    assert!(fake.calls.borrow().is_empty());
}
