//! The capture panel. `state` decides, this file runs what it decides.

mod agent_pick;
mod below;
mod choosing;
mod connections;
mod context;
mod copy;
mod editing;
mod field_grow;
mod hint;
mod history;
mod hook_actions;
mod hooks_host;
mod keys;
mod list_row;
#[cfg(test)]
mod mod_tests;
#[cfg(test)]
mod motion_tests;
mod note_edit;
mod opening;
mod perf;
mod reading;
mod reload;
mod search;
mod settings_host;
mod settings_io;
mod spin;
#[cfg(test)]
mod star_tests;
mod state;
mod summary_view;
mod tabs;
mod toast;
mod trash;
mod view;

use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

use rune::{
    Align, App, AppHandle, AppSpec, DisplayTarget, FrameOutcome, OverlayPlacement, RunOptions,
    ScreenEdge, Shortcut, ShortcutError, Tx, Waker, WindowOptions, WindowSpec,
};
use sigil_core::config::Config;
use sigil_core::paths::home_dir;
use sigil_core::{Paths, Store, StoreHandle, Written};

use crate::app;
use crate::app::url::{self, Url};
use hint::HintState;
use perf::Perf;
use reload::{Hotkey, Loader};
use sigil::ui::tokens::{CORNER, FIELD_ROW, WIDTH};
use state::{Effect, Panel};

/// The Rune state: the panel's own state beside the handles that run its effects.
struct Host {
    panel: Panel,
    me: AppHandle<Host>,
    store: StoreHandle,
    /// Where this panel lives. The current `Config` is `panel.config.current`.
    paths: Paths,
    loader: Loader,
    hotkey: Hotkey,
    perf: Perf,
    origin: Instant,
    /// The clock of the frame being built, which the view cannot read from `Cx`.
    frame_now: Instant,
    arrival: opening::Arrival,
    /// Hears ⌘ while the panel shows. The panel never activates Sigil, so its window does not.
    modifiers: Option<sigil_mac::ModifierMonitor>,
    /// The star's turn while Sigil works in the background.
    spin: spin::Spin,
    /// Center-out circular hover reveal for the star's orange fill.
    star_hover: opening::StarHover,
    /// The built-in agents being checked.
    checks: settings_host::AgentChecks,
}

impl Host {
    /// The state's time is Rune's logical clock, so a headless script runs the toast and the
    /// autosave on its virtual time. Natively it tracks the wall clock.
    fn at(&self, clock: f64) -> Instant {
        self.origin + Duration::from_secs_f64(clock.max(0.0))
    }

    fn now(&self, tx: &Tx) -> Instant {
        self.at(tx.clock())
    }

    fn run(&mut self, effects: impl IntoIterator<Item = Effect>, tx: &mut Tx) {
        for effect in effects {
            match effect {
                Effect::Capture => {
                    self.star_hover.reset();
                    let (now, context) = (self.now(tx), context::capture());
                    let roll = std::hash::BuildHasher::hash_one(
                        &std::hash::RandomState::new(),
                        Instant::now(),
                    );
                    self.panel.advance_prompt(jiff::Zoned::now().hour(), roll);
                    self.panel.on_summon(now, context);
                    self.panel.tabs.refresh();
                    if self.panel.opening.expects_frame() {
                        self.arrival.expect();
                    }
                }
                Effect::CheckConfig => self.check_config(),
                Effect::Place => self.me.place(
                    DisplayTarget::UnderPointer,
                    OverlayPlacement::Edge {
                        edge: ScreenEdge::Top,
                        margin: 180.0,
                        align: Align::Center,
                        inset: 0.0,
                    },
                ),
                Effect::Show => {
                    self.me.show();
                    self.watch_modifiers();
                }
                Effect::Hide => {
                    self.star_hover.reset();
                    // A scripted window can also report visibility and play the close.
                    if opening::animates() && self.me.is_visible() {
                        self.panel.opening.start_close(self.now(tx));
                        tx.wake_after(Duration::ZERO);
                    } else {
                        self.hide_now();
                    }
                }
                Effect::Focus => self.me.focus(),
                Effect::SaveDraft(draft) => self.store.save_draft(draft),
                Effect::Commit(draft) => self.store.commit(draft),
                Effect::ClearDraft(draft) => self.store.clear_draft(draft),
                Effect::RevealRow(key) => tx.scroll_into_view_in("list", key),
                Effect::RevealLine(key) => tx.scroll_into_view_in("sections", key),
                Effect::MarkClosed { thread, kind } => {
                    let at = sigil_hooks::overview::clock().timestamp();
                    self.panel.tabs.today_summary.close_as(thread, kind, at);
                }
                Effect::RefreshAgents => self.panel.tabs.agents.request(),
                Effect::RefreshHooks => self.panel.tabs.hooks.request(),
                Effect::RefreshSummary => self.panel.tabs.request_summary(),
                Effect::AdvanceSummary => {
                    self.request_summary_now(false);
                }
                Effect::RebuildSummary => {
                    self.request_summary_now(true);
                }
                Effect::RefreshTracking => self.panel.tabs.settings.request(),
                Effect::ApplyEdit(edit) => self.apply_edit(edit),
                Effect::CheckAgent(id) => self.check_agent(id, tx),
                Effect::ChangeTracking { tool, install } => self.change_tracking(tool, install),
                Effect::ToggleHook { path, enable } => self.toggle_hook(path, enable),
                Effect::RunHook { id } => self.run_hook(id, tx),
                Effect::ApplyHookEdit { path, field, value } => {
                    self.apply_hook_edit(path, field, value)
                }
                Effect::CreateHook { title } => self.create_hook(title),
                Effect::Toast(words) => {
                    let wake = self.panel.show_toast(self.now(tx), words);
                    self.run(wake, tx);
                }
                Effect::OpenConfig => {
                    let file = self.paths.config_file();
                    self.run([Effect::Open(file)], tx);
                }
                Effect::OpenContext => {
                    let file = self.paths.context_file();
                    if !file.exists() {
                        let _ = sigil_core::writer::write_atomic(
                            &file,
                            crate::summary::CONTEXT_STARTER.as_bytes(),
                            sigil_core::writer::Mode::CreateNew,
                        );
                    }
                    self.run([Effect::Open(file)], tx);
                }
                Effect::EditCapture(key) => {
                    if let Some(path) = crate::summary::resolve_note_path(&self.paths, &key) {
                        self.edit_note(path, tx);
                    }
                }
                Effect::JumpToCapture { key, at } => {
                    if let Some(path) = crate::summary::resolve_note_path(&self.paths, &key) {
                        let day = at.to_zoned(jiff::tz::TimeZone::system());
                        self.panel.tabs.set_view(tabs::View::List);
                        self.panel.tabs.picked = Some(path);
                        self.panel.tabs.notes.jump_to_day(day);
                    }
                }
                Effect::Copy(words) => {
                    tx.copy(words);
                    self.run([Effect::Toast("Copied".to_owned())], tx);
                }
                Effect::OpenUrl(url) => open_url(url),
                Effect::Wake(after) => tx.wake_after(after),
                Effect::Open(path) => {
                    if !open_if_present(&path, open) {
                        self.panel.forget_note(&path);
                        self.panel.tabs.refresh();
                    }
                }
                Effect::EditNote(path) => self.edit_note(path, tx),
                Effect::SaveNote { path, body } => self.store.edit(sigil_core::Edit {
                    path,
                    body,
                    edited: jiff::Timestamp::now(),
                }),
                Effect::TrashNote(path) => self.trash_note(path),
                Effect::RestoreTrash { from, to } => self.store.restore(from, to),
                Effect::Quit => self.me.quit(),
            }
        }
    }

    /// Hides the window, which hands focus back to the app the panel came over.
    fn hide_now(&mut self) {
        self.star_hover.reset();
        self.panel.opening.end_close();
        self.me.hide();
        self.modifiers = None;
    }

    /// Feeds the modifiers held in the app in front to the tabs, as the window would.
    fn watch_modifiers(&mut self) {
        if self.modifiers.is_some() || cfg!(test) || rune::is_headless() {
            return;
        }
        let me = self.me.clone();
        self.modifiers = sigil_mac::ModifierMonitor::start(move |held| {
            let mods = rune::Mods {
                cmd: held.cmd,
                shift: held.shift,
                alt: held.alt,
                ctrl: held.ctrl,
                ..rune::Mods::default()
            };
            me.update(move |host: &mut Host, tx| keys::on_mods(host, mods, tx));
        });
    }

    fn on_written(&mut self, written: Written, tx: &mut Tx) {
        match &written {
            Written::Draft { durable, .. } => self.perf.draft_durable(*durable),
            Written::DraftFailed { error, .. } => {
                eprintln!("sigil panel: draft not saved: {error}")
            }
            Written::ClearFailed(error) => eprintln!("sigil panel: draft not cleared: {error}"),
            Written::CommitFailed { error, .. } => {
                eprintln!("sigil panel: note not saved: {error}")
            }
            Written::Separated {
                id,
                parent,
                undo,
                result,
            } => {
                let words = match result {
                    Ok(()) => {
                        let tabs = &mut self.panel.tabs;
                        tabs.undo_link = (!*undo).then_some((*id, *parent));
                        if let Some(i) = tabs.notes.by_key.get(&crate::summary::NoteKey::Id(*id)) {
                            let c = &mut tabs.notes.captures[*i];
                            c.separate = !*undo;
                            c.parent = if *undo { *parent } else { None };
                        }
                        if tabs.history.as_ref().is_some_and(|h| h.selected == *id) {
                            let history = tabs.history_for(*id);
                            tabs.history = Some(history);
                        }
                        tabs.notes.request();
                        if *undo {
                            "Link restored"
                        } else {
                            "Note separated"
                        }
                    }
                    Err(e) => {
                        eprintln!("sigil panel: could not separate note: {e}");
                        "Couldn’t separate note"
                    }
                };
                self.panel.toast = Some(toast::Toast::saying(self.now(tx), words));
                self.run([Effect::Wake(toast::SHOWN_FOR)], tx);
            }
            Written::Committed { .. } => self.panel.tabs.notes.request(),
            Written::Edited { .. } => {
                self.panel.tabs.notes.request();
                let effects = self.panel.on_note_saved(self.now(tx));
                self.run(effects, tx);
            }
            Written::EditFailed { edit, error } => {
                eprintln!("sigil panel: note edit not saved: {error}");
                self.panel
                    .on_note_failed((**edit).clone(), &error.to_string());
            }
            Written::Trashed { from, trashed_to } => {
                let now = self.now(tx);
                let effects = self.panel.on_trashed(now, from.clone(), trashed_to.clone());
                self.run(effects, tx);
            }
            Written::Restored { .. } => {
                let effects = self.panel.on_restored(self.now(tx));
                self.run(effects, tx);
            }
            Written::TrashFailed { path, error } => {
                self.panel.on_trash_failed(path, &error.to_string())
            }
            Written::RestoreFailed { to, error, .. } => {
                self.panel.on_trash_failed(to, &error.to_string())
            }
        }
        if matches!(
            written,
            Written::Committed { .. }
                | Written::Separated { result: Ok(()), .. }
                | Written::Edited { .. }
                | Written::Trashed { .. }
                | Written::Restored { .. }
        ) {
            let effects = self.panel.on_notes_changed(self.now(tx));
            self.run(effects, tx);
        }
        let effect = self.panel.on_written(written);
        self.run(effect, tx);
        if self.panel.shown {
            self.panel
                .sync_field_grow(self.now(tx), opening::animates());
        }
    }

    /// Runs an immediate summary advance or rebuild and clears the new-note debounce only when
    /// the worker accepts the request.
    fn request_summary_now(&mut self, rebuild: bool) -> bool {
        let accepted = if rebuild {
            self.panel.tabs.today_summary.rebuild_now()
        } else {
            self.panel.tabs.today_summary.advance_now()
        };
        if accepted {
            self.panel.clear_summary_debounce();
        }
        accepted
    }

    pub(super) fn on_star_hover(&mut self, hovered: bool, tx: &mut Tx) {
        self.on_star_hover_with_motion(hovered, opening::animates(), tx);
    }

    fn on_star_hover_with_motion(&mut self, hovered: bool, animates: bool, tx: &mut Tx) {
        self.star_hover.on_hover(hovered, animates);
        tx.live_only();
    }

    pub(super) fn press_star(&mut self, rebuild: bool, tx: &mut Tx) {
        self.press_star_with_motion(rebuild, opening::animates(), tx);
    }

    fn press_star_with_motion(&mut self, rebuild: bool, animates: bool, tx: &mut Tx) {
        if self.panel.tabs.today_summary.enabled() {
            let accepted = self.request_summary_now(rebuild);
            if let Some(after) = self.spin.nudge(self.now(tx), animates) {
                tx.wake_after(after);
            }
            self.star_hover.sync_static(self.spin.static_filled());
            if !animates && accepted {
                let words = if rebuild {
                    "Rebuilding summary"
                } else {
                    "Refreshing summary"
                };
                self.run([Effect::Toast(words.to_owned())], tx);
            }
            tx.focus("field", false);
            return;
        }
        if self.panel.holds_note() {
            self.run(
                [Effect::Toast(
                    "Choose a summary agent in Settings".to_owned(),
                )],
                tx,
            );
            tx.focus("field", false);
            return;
        }
        let effect = self.panel.select_tab(tabs::Tab::Settings);
        let row = format!("setting-{}", sigil_core::Setting::SummaryAgent.key());
        self.panel.tabs.settings.picked = Some(row.clone());
        self.run(
            effect.into_iter().chain([
                Effect::RevealRow(row),
                Effect::Toast("Choose a summary agent".to_owned()),
            ]),
            tx,
        );
        tx.focus("field", false);
    }

    pub(super) fn on_field_layout(&mut self, height: f32, tx: &mut Tx) {
        let now = self.now(tx);
        let animate = opening::animates() && self.panel.opening.stage >= opening::Stage::Full;
        self.panel
            .field_grow
            .observe_field(height, self.panel.multi_line(), now, animate);
        if self.panel.field_grow.animating(now) {
            tx.wake_after(Duration::ZERO);
        }
    }
}

struct Setup {
    paths: Paths,
    config: Config,
    /// The stamp of the file `config` was read from.
    stamp: reload::Stamp,
    /// The chord to register, which `window` replaces with the default for one that is no chord.
    hotkey: String,
}

impl Setup {
    fn load() -> sigil_core::Result<Setup> {
        let home = home_dir(std::env::var_os("SIGIL_HOME"), std::env::var_os("HOME"))?;
        let file = home.join("config.yaml");
        let stamp = reload::stamp(&file);
        let config = Config::load(&file)?;
        Ok(Setup {
            paths: Paths::new(home, &config),
            hotkey: config.hotkey.clone(),
            config,
            stamp,
        })
    }

    /// Runs when the app starts. `load_draft` recovers pending commits in `state/`, so it runs
    /// before the writer takes a job.
    fn open(
        self,
        me: AppHandle<Host>,
        perf: Perf,
        arrival: opening::Arrival,
    ) -> Result<Host, Box<dyn std::error::Error>> {
        let paths = self.paths.clone();
        let store = Store::new(self.paths.clone());
        let restored = store.load_draft().unwrap_or_else(|error| {
            eprintln!("sigil panel: the saved draft was not restored: {error}");
            None
        });
        let follow_ups = store.follow_ups().unwrap_or_else(|e| {
            eprintln!("sigil panel: could not read follow-ups: {e}");
            vec![]
        });
        let writer = me.clone();
        let store = StoreHandle::spawn(store, move |written| {
            writer.update(move |host: &mut Host, tx| host.on_written(written, tx));
        })?;
        let origin = Instant::now();
        let starter = me.clone();
        let mut host = Host {
            panel: Panel::new(origin, restored, HintState::default()),
            me,
            store,
            paths: self.paths,
            loader: Loader::default(),
            hotkey: Hotkey::new(self.hotkey),
            perf,
            origin,
            frame_now: origin,
            arrival,
            modifiers: None,
            spin: spin::Spin::default(),
            star_hover: opening::StarHover::default(),
            checks: Default::default(),
        };
        host.panel.tabs.failed_follow_ups = follow_ups;
        host.panel.config = reload::ConfigState::new(self.config.clone(), self.stamp);
        host.panel.tabs.attach(paths.clone());
        host.panel.search.attach(paths.clone());
        host.panel
            .tabs
            .settings
            .attach(paths.clone(), self.config.clone());
        host.panel.tabs.today_summary.attach(paths, self.config);
        starter.update(|host: &mut Host, _| host.start_hotkey());
        Ok(host)
    }
}

fn on_hotkey(s: &mut Host, tx: &mut Tx) {
    let at = Instant::now();
    let interrupting = s.panel.opening.closing();
    let effects = s.panel.on_hotkey();
    let summoning = effects.contains(&Effect::Show);
    if summoning {
        s.perf.summoned(at);
    }
    s.run(effects, tx);
    if summoning {
        // A summon resets the opening to the field row, while the window is still as tall as the
        // rows it showed last. Rune's launcher refresh animates a height change after order-in,
        // so without this the window collapses over about 300 ms, a resize on every frame.
        tx.instant();
        if interrupting {
            tx.resize_window_instant((WIDTH, FIELD_ROW));
        }
    }
}

fn poll(s: &mut Host, clock: f64, tx: &mut Tx) -> bool {
    let now = s.at(clock);
    // `frame_now` is still the clock of the frame the hook last reported.
    let drawn = std::mem::replace(&mut s.frame_now, now);
    let reloaded = s.loader.take().map(|landed| s.on_config_read(landed, tx));
    let (toast_gone, mut effects) = s.panel.on_toast_due(now);
    effects.extend(s.panel.on_autosave_due(now));
    effects.extend(s.panel.on_undo_due(now));
    effects.extend(s.panel.on_summary_due(now));
    let (tabs_changed, wake) = s.panel.on_tabs_due(now);
    effects.extend(wake);
    s.run(effects, tx);
    if s.panel.shown {
        opening::arrive(&mut s.panel.opening, &s.arrival, drawn);
    }
    reloaded.unwrap_or(false)
        | toast_gone
        | tabs_changed
        | closing(s, now, tx)
        | (s.panel.shown && opening::tick(&mut s.panel.opening, now, tx))
        | (s.panel.shown && s.panel.field_grow.tick(now, tx))
        | spin_tick(s, now, tx)
}

/// Turns the star while the summary agent reads or a hook the user started runs, and asks for
/// frames only until it rests again. Under Reduce Motion, holds a static filled state instead.
fn spin_tick(s: &mut Host, now: Instant, tx: &mut Tx) -> bool {
    if !s.panel.shown {
        s.star_hover.reset();
        return s.spin.stop();
    }
    let step = s.spin.update(s.panel.tabs.busy(), opening::animates(), now);
    s.star_hover.sync_static(s.spin.static_filled());
    if let Some(after) = step.wake {
        tx.wake_after(after);
    }
    step.redraw
}

/// Plays the close while the panel is still on screen, and hides it at the end. A summon during
/// the close started a new opening, which has no close.
fn closing(s: &mut Host, now: Instant, tx: &mut Tx) -> bool {
    if s.panel.shown || !s.panel.opening.closing() {
        return false;
    }
    if s.panel.opening.closed(now) {
        s.hide_now();
        return false;
    }
    opening::tick(&mut s.panel.opening, now, tx)
}

/// Hands `path` to `opener` unless the note was deleted while the panel stayed open, which the
/// default editor would answer with an error dialog. Returns whether it was handed over.
fn open_if_present(path: &Path, opener: impl FnOnce(PathBuf)) -> bool {
    if path.is_file() {
        opener(path.to_path_buf());
        return true;
    }
    eprintln!("sigil panel: open {}: the note is gone", path.display());
    false
}

/// `open` hands the note to its default editor and returns, but a child nobody waits for stays
/// a zombie until the panel exits, so a thread waits for it.
fn open(path: PathBuf) {
    std::thread::spawn(move || {
        let opened = app::launch_services::open_file(&path);
        match opened {
            Ok(status) if status.success() => {}
            Ok(status) => eprintln!("sigil panel: open {}: {status}", path.display()),
            Err(error) => eprintln!("sigil panel: open {}: {error}", path.display()),
        }
    });
}

/// Only a web address with nothing hidden in it goes to `open`, which would also launch a file
/// or another app's scheme.
fn openable(url: &str) -> bool {
    (url.starts_with("http://") || url.starts_with("https://"))
        && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// A headless run has no screen to open a browser on, so it only says what it would open.
fn open_url(url: String) {
    if !openable(&url) {
        eprintln!("sigil panel: not a web address, so it was not opened");
        return;
    }
    if cfg!(test) || rune::is_headless() {
        eprintln!("sigil panel: headless, not opening {url}");
        return;
    }
    std::thread::spawn(move || match app::launch_services::open_url(&url) {
        Ok(status) if status.success() => {}
        Ok(status) => eprintln!("sigil panel: open {url}: {status}"),
        Err(error) => eprintln!("sigil panel: open {url}: {error}"),
    });
}

fn attach_waker(s: &mut Host, waker: Waker) {
    s.loader.set_waker(waker.clone());
    s.panel.search.set_waker(waker.clone());
    s.panel.tabs.set_waker(waker);
}

/// A link from outside: `open sigil://summon`, `sigil quit`, `sigil://open?note=<id>`.
fn on_url(s: &mut Host, raw: &str, tx: &mut Tx) {
    match url::parse(raw) {
        Ok(Url::Summon) if !s.panel.shown => on_hotkey(s, tx),
        Ok(Url::Summon) => s.run(vec![Effect::Focus], tx),
        Ok(Url::Open(id)) => app::open_note(id),
        Ok(Url::Quit) => {
            let effects = s.panel.on_quit();
            s.run(effects, tx);
        }
        Err(rejected) => eprintln!(
            "sigil panel: ignored link {}: {rejected}",
            url::preview(raw)
        ),
    }
}

/// A dead hotkey in an app with no Dock icon is invisible, so say why on stderr.
fn report_shortcut_error(
    me: &AppHandle<Host>,
    error: &ShortcutError,
    hotkey: &str,
    config_file: &str,
) {
    match error {
        ShortcutError::Conflict => {
            let owner = hotkey
                .parse::<Shortcut>()
                .ok()
                .and_then(|chord| me.shortcut_owner(&chord));
            tell(&format!(
                "Conflict, {hotkey} is taken (owner: {}). Set `hotkey` in {config_file} to a free chord.",
                owner.as_deref().unwrap_or("unknown"),
            ));
        }
        other => tell(&format!(
            "{hotkey} did not register ({other}). Set `hotkey` in {config_file}."
        )),
    }
}

/// Makes launchd's jobs match `hooks/*.yaml` on every launch. It runs `sigil hooks sync` as a child,
/// so a slow `launchctl` never holds the UI thread and a failure stays out of the panel.
fn sync_schedules() {
    let spawned = std::env::current_exe().and_then(|exe| {
        Command::new(exe)
            .args(["hooks", "sync"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .spawn()
    });
    match spawned {
        Ok(mut child) => {
            std::thread::spawn(move || drop(child.wait()));
        }
        Err(error) => eprintln!("sigil panel: hooks sync did not start: {error}"),
    }
}

fn tell(problem: &str) {
    eprintln!("sigil panel: {problem}");
}

/// The store assumes one writer, so a second panel on a home would write duplicate notes and
/// could commit the other's unfinished draft. The lock lives as long as the returned file.
fn lock_home(paths: &Paths) -> Result<File, String> {
    let home = paths.home.display();
    let file = File::options()
        .create(true)
        .append(true)
        .open(paths.state.join("panel.lock"))
        .map_err(|error| format!("{home}: {error}"))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(format!("another panel already runs on {home}")),
        Err(TryLockError::Error(error)) => Err(format!("{home}: {error}")),
    }
}

/// A chord Rune cannot parse registers nothing, and a dead hotkey in an app with no Dock icon
/// is invisible, so it falls back to the default and says why.
fn chord(hotkey: &str, config_file: &str) -> (String, Option<String>) {
    if hotkey.parse::<Shortcut>().is_ok() {
        return (hotkey.to_owned(), None);
    }
    let default = Config::default().hotkey;
    let warning =
        format!("sigil panel: hotkey {hotkey:?} in {config_file} is not a chord, using {default}");
    (default, Some(warning))
}

pub fn run(rune_args: Vec<String>) -> ExitCode {
    let setup = match Setup::load() {
        Ok(setup) => setup,
        Err(error) => {
            // A stale notes_dir would split the notes, so the panel still stops.
            eprintln!("sigil panel: {error}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(error) = setup.paths.ensure() {
        eprintln!("sigil panel: {error}");
        return ExitCode::FAILURE;
    }
    let _lock = match lock_home(&setup.paths) {
        Ok(lock) => lock,
        Err(error) => {
            eprintln!("sigil panel: {error}");
            return ExitCode::FAILURE;
        }
    };
    // A window factory ignores App::accessory; only RunOptions keeps the Dock icon away.
    let options = RunOptions { accessory: true };
    let run = rune::try_run_windows_with_args(options, rune_args, move |_| [window(setup)]);
    match run {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("sigil panel: {error}");
            ExitCode::FAILURE
        }
    }
}

fn window(mut setup: Setup) -> WindowSpec<Host> {
    let spec = AppSpec {
        poll: Some(poll),
        setup: Some(attach_waker),
        on_key: Some(keys::on_key),
        ..AppSpec::new("Sigil", (WIDTH, FIELD_ROW), || unreachable!(), view::view)
    };
    let perf = Perf::from_env(setup.paths.state.clone());
    let config_file = setup.paths.config_file().display().to_string();
    let (hotkey, warning) = chord(&setup.config.hotkey, &config_file);
    if let Some(warning) = warning {
        eprintln!("{warning}");
    }
    setup.hotkey = hotkey;
    let app = App::new(spec).windowless();
    let me = app.handle();
    let frames = perf.clone();
    let arrival = opening::Arrival::default();
    let (seen, window, headless) = (arrival.clone(), me.clone(), rune::is_headless());
    let app = app
        .fit_content_height()
        .on_focus(|s: &mut Host, keys, _| s.panel.on_focus(keys))
        .on_modifiers(keys::on_mods)
        .on_open_url(on_url)
        .on_ready(|_| sync_schedules())
        .on_frame_encoded(move |frame| {
            frames.frame(frame);
            // Rune draws a hidden launcher's frames too, so only a frame drawn while the
            // window is shown starts the opening. Scripts also run without a native window.
            let shown = headless || window.is_visible();
            if frame.outcome() == FrameOutcome::Drawn && shown && seen.arrived() {
                window.wake();
            }
        })
        .init(move || {
            setup.open(me, perf, arrival).unwrap_or_else(|error| {
                eprintln!("sigil panel: {error}");
                std::process::exit(1)
            })
        });
    // Circular, like the plate's El::radius and the design's CSS; corner_radius alone is continuous.
    let native = WindowOptions::launcher_panel()
        .macos(|n| n.corner_radius(CORNER).corner_curve_circular().shadow(true));
    WindowSpec::from_app("panel", app).options(native)
}
