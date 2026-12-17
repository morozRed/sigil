//! The design's four-stage opening. `pose` and `badge` are pure functions of the state and the
//! frame's time, so a headless script and the app draw the same frame. The only per-frame work
//! is `tick`, and it stops when the plate has settled, so a key typed after that pays nothing.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

use rune::{Anim, CubicBezier, Curve, Easing, El, Live, Spring, Transition, Tx, col, el};

use sigil::ui::badge;
use sigil::ui::tokens::{CORNER, EASE, FIELD_ROW, K, PLATE, PLATE_EDGE, ROLL, WIDTH};

/// `summon.html`'s `--k` stages in seconds, already times `K`.
const fn ms(design_ms: f32) -> f32 {
    design_ms * K / 1000.0
}

const FIELD_AT: f32 = ms(260.0);
const FULL_AT: f32 = ms(780.0);
/// When the last of stages 1 to 3 settles: the plate's roll, 320 ms after it starts.
const REST_AT: f32 = FIELD_AT + ms(320.0);

const MARK: f32 = 28.0;
/// The star's top, centred in the 48 pt field row.
const MARK_TOP: f32 = 10.0;
const STAR_LEFT: f32 = 14.0;
const STAR_SCALE_FROM: f32 = 0.7;
/// A field at opacity 0, or under a plate at 0, takes no focus and loses a key typed into it
/// (spike A7). Rune does not ask again once the plate shows, so the first frame must already
/// let the field hold it.
const HIDDEN: f32 = 0.01;
/// How long a summon waits for its first visible frame before the clock starts anyway, so a
/// frame hook that never reports one leaves a late opening and not a blank panel.
const STALL_LIMIT: f32 = 1.0;

const DRAW: CubicBezier = CubicBezier::new(0.45, 0.0, 0.2, 1.0);
/// CSS `ease-out`, the curve `.r-input > *` fades on.
const EASE_OUT: CubicBezier = CubicBezier::new(0.0, 0.0, 0.58, 1.0);
/// The close, the design's `hide()` sped up so a dismiss feels quick: the rows fold up, then the
/// opening's roll and star play backwards.
const FOLD: f32 = 0.2;
const UNROLL: f32 = 0.3;
const CLOSE_END: f32 = FOLD + UNROLL;

/// Stage 4's downward extension of the plate and window.
const EXTEND: Spring = Spring::new(0.25, 0.0);

/// Duration of the star hover fill's center-out reveal and recede, with proportional reversal.
const STAR_FILL_ENTER_SECS: f32 = 0.22;
const STAR_FILL_EXIT_SECS: f32 = 0.20;

/// Drives the star's center-out circular fill clip via a live size fraction (`0.0` at rest to
/// `1.0` full reveal) so hover enter/exit runs on Rune's scene tracks with zero view commits and
/// zero idle polling.
#[derive(Clone, Debug)]
pub struct StarHover {
    hovered: bool,
    static_filled: bool,
    reveal: Live<f32>,
}

impl Default for StarHover {
    fn default() -> Self {
        Self {
            hovered: false,
            static_filled: false,
            reveal: Live::new(0.0),
        }
    }
}

impl StarHover {
    fn target(&self) -> f32 {
        if self.hovered || self.static_filled {
            1.0
        } else {
            0.0
        }
    }

    pub fn reveal(&self) -> &Live<f32> {
        &self.reveal
    }

    pub fn on_hover(&mut self, hovered: bool, animates: bool) {
        if self.hovered == hovered {
            return;
        }
        self.hovered = hovered;
        let target = self.target();
        if animates && !self.static_filled {
            self.reveal.set(target);
        } else {
            self.reveal.snap(target);
        }
    }

    pub fn sync_static(&mut self, static_filled: bool) {
        if self.static_filled == static_filled {
            return;
        }
        self.static_filled = static_filled;
        self.reveal.snap(self.target());
    }

    pub fn reset(&mut self) {
        self.hovered = false;
        self.static_filled = false;
        self.reveal.snap(0.0);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stage {
    /// 1. The outlined star draws itself.
    Sigil,
    /// 2 and 3. The plate rolls open and the field fades in behind the star.
    Field,
    /// 4. The plate extends to the rows below the field.
    Full,
}

impl Stage {
    pub fn at(elapsed: f32) -> Stage {
        if elapsed < FIELD_AT {
            Stage::Sigil
        } else if elapsed < FULL_AT {
            Stage::Field
        } else {
            Stage::Full
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct OpeningState {
    pub stage: Stage,
    pub started: Instant,
    pub snapped: bool,
    /// The clock runs. It starts at the first frame drawn on the shown window (`arrive`), so
    /// neither the hidden pre-render nor the occluded wait after the summon (risk 24) uses up
    /// the opening. Until then the pose is the opening's first, and `started` is the summon.
    anchored: bool,
    /// Stages 1 to 3 have finished drawing.
    rested: bool,
    /// A snap that no commit has drawn yet.
    unseen: bool,
    /// The close began here: the opening plays backwards, then the window hides.
    closing: Option<Instant>,
    pub dismissed: bool,
}

impl OpeningState {
    fn new(now: Instant, reduced: bool) -> OpeningState {
        OpeningState {
            stage: if reduced { Stage::Full } else { Stage::Sigil },
            started: now,
            snapped: reduced,
            anchored: reduced,
            rested: reduced,
            unseen: false,
            closing: None,
            dismissed: false,
        }
    }

    /// Esc or the hotkey: the rows fold up, the field rolls back into the star and the star
    /// undraws. `closed` says when the window can hide.
    pub fn start_close(&mut self, now: Instant) {
        self.closing.get_or_insert(now);
    }

    /// The window hid, so the close is over.
    pub fn end_close(&mut self) {
        self.closing = None;
        self.dismissed = true;
    }

    pub fn closing(&self) -> bool {
        self.closing.is_some()
    }

    /// The close has played out.
    pub fn closed(&self, now: Instant) -> bool {
        self.closing
            .is_some_and(|since| now.saturating_duration_since(since).as_secs_f32() >= CLOSE_END)
    }

    /// True until the first visible frame starts the clock.
    pub fn expects_frame(&self) -> bool {
        !self.anchored
    }

    fn elapsed(&self, now: Instant) -> f32 {
        if !self.anchored {
            return 0.0;
        }
        now.saturating_duration_since(self.started).as_secs_f32()
    }

    /// Advance to the frame at `now`. `redraw` says the pose changed, and `wake` when the next
    /// frame is due. Before the first visible frame only the stall limit is asked for. Both are
    /// empty once a key snapped the opening and once stage 4 began.
    fn step(&mut self, now: Instant) -> Step {
        if self.snapped {
            return Step {
                redraw: std::mem::take(&mut self.unseen),
                wake: None,
            };
        }
        if !self.anchored {
            let waited = now.saturating_duration_since(self.started).as_secs_f32();
            if waited < STALL_LIMIT {
                return Step {
                    redraw: false,
                    wake: Some(Duration::from_secs_f32(STALL_LIMIT - waited)),
                };
            }
            self.started = now;
            self.anchored = true;
        }
        let elapsed = self.elapsed(now);
        let stage = Stage::at(elapsed);
        if elapsed < REST_AT {
            self.stage = stage;
            return Step {
                redraw: true,
                wake: Some(Duration::ZERO),
            };
        }
        let resting = !self.rested;
        self.rested = true;
        let redraw = resting || stage != self.stage;
        self.stage = stage;
        let wake =
            (resting && stage < Stage::Full).then(|| Duration::from_secs_f32(FULL_AT - elapsed));
        Step { redraw, wake }
    }
}

struct Step {
    redraw: bool,
    wake: Option<Duration>,
}

const IDLE: u8 = 0;
const WAITING: u8 = 1;
const SEEN: u8 = 2;

/// Carries "a frame is on screen" from Rune's frame hook to `poll`. Rune also draws a hidden
/// launcher's frames and keeps polling a shown window it cannot yet draw, so neither the summon
/// nor the first poll is the moment the user sees the panel.
#[derive(Clone, Default)]
pub struct Arrival(Arc<AtomicU8>);

impl Arrival {
    /// A summon started an opening that waits for its first visible frame.
    pub fn expect(&self) {
        self.0.store(WAITING, Ordering::Release);
    }

    /// A frame was drawn on a shown window. True when an opening was waiting for it.
    pub fn arrived(&self) -> bool {
        self.0
            .compare_exchange(WAITING, SEEN, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    fn take(&self) -> bool {
        self.0
            .compare_exchange(SEEN, IDLE, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }
}

/// Called once per summon. The opening begins at `now`.
pub fn start(now: Instant) -> OpeningState {
    OpeningState::new(now, reduces_motion())
}

/// Starts the clock at `drawn`, the time of the first frame on screen, once `arrival` says it
/// came. That frame was built at the opening's first pose, so it is the opening's time 0.
pub fn arrive(state: &mut OpeningState, arrival: &Arrival, drawn: Instant) {
    if arrival.take() && !state.anchored {
        state.started = drawn;
        state.anchored = true;
    }
}

/// Called from `poll` before each frame. True when the pose changed, so the view is rebuilt.
pub fn tick(state: &mut OpeningState, now: Instant, tx: &mut Tx) -> bool {
    if let Some(since) = state.closing {
        let elapsed = now.saturating_duration_since(since).as_secs_f32();
        tx.wake_after(Duration::ZERO);
        // The fold rides the extension spring. Rune lands the layout of a commit no input caused,
        // as the close's polls are, so the fold asks for its motion. After it, the window holds
        // the field row.
        if elapsed >= FOLD {
            tx.instant();
        } else {
            tx.animated();
        }
        return true;
    }
    let step = state.step(now);
    if let Some(after) = step.wake {
        tx.wake_after(after);
    }
    if step.redraw {
        if state.stage < Stage::Full || state.snapped {
            tx.instant();
        } else {
            tx.animated();
        }
    }
    step.redraw
}

/// The first key snaps the opening to its settled pose. Nothing else happens here, because a
/// key's frame is what the speed budgets time.
pub fn on_key(state: &mut OpeningState, _now: Instant) {
    if !state.snapped {
        state.snapped = true;
        state.stage = Stage::Full;
        state.unseen = true;
    }
}

/// What the plate and the star look like this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    stage: Stage,
    /// Stage 4 has begun, so everything lays out as the settled panel, and a taller `below`
    /// extends the window.
    extended: bool,
    shell: Shell,
    /// The field row's opacity.
    field: f32,
    star: Star,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Shell {
    width: f32,
    height: f32,
    top: f32,
    radius: f32,
    opacity: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Star {
    opacity: f32,
    scale: f32,
    /// How much of the outline is drawn, 0 to 1.
    drawn: f32,
    left: f32,
    /// Turns done, 0 to 1. The star turns minus 360 degrees once.
    turn: f32,
}

impl Pose {
    pub const SETTLED: Pose = Pose {
        stage: Stage::Full,
        extended: true,
        shell: Shell {
            width: WIDTH,
            height: FIELD_ROW,
            top: 0.0,
            radius: CORNER,
            opacity: 1.0,
        },
        field: 1.0,
        star: Star {
            opacity: 1.0,
            scale: 1.0,
            drawn: 1.0,
            left: STAR_LEFT,
            turn: 1.0,
        },
    };

    fn at(elapsed: f32) -> Pose {
        let stage = Stage::at(elapsed);
        if elapsed >= REST_AT {
            // The plate holds its settled size, as the design holds a beat with only the input,
            // and takes the settled panel's own layout when stage 4 begins.
            return Pose {
                stage,
                extended: stage == Stage::Full,
                ..Pose::SETTLED
            };
        }
        let curve = |b: CubicBezier, since: f32, length: f32| {
            Easing::CubicBezier(b).eval(((elapsed - since) / length).clamp(0.0, 1.0))
        };
        let linear = |since: f32, length: f32| ((elapsed - since) / length).clamp(0.0, 1.0);
        let lerp = |from: f32, to: f32, t: f32| from + (to - from) * t;

        let roll = curve(ROLL, FIELD_AT, ms(320.0));
        let star_from = STAR_LEFT + WIDTH / 2.0 - MARK;
        Pose {
            stage,
            extended: false,
            shell: Shell {
                width: lerp(MARK, WIDTH, roll),
                height: FIELD_ROW,
                top: 0.0,
                radius: CORNER,
                // `#shell` is at opacity 0 until `data-stage` reaches `field`, so stage 1 shows the
                // star alone.
                opacity: linear(FIELD_AT, ms(90.0)).max(HIDDEN),
            },
            field: lerp(
                HIDDEN,
                1.0,
                curve(EASE_OUT, FIELD_AT + ms(140.0), ms(150.0)),
            ),
            star: Star {
                opacity: linear(0.0, ms(120.0)),
                scale: lerp(STAR_SCALE_FROM, 1.0, curve(EASE, 0.0, ms(160.0))),
                drawn: curve(DRAW, 0.0, ms(260.0)),
                left: lerp(star_from, STAR_LEFT, roll),
                turn: roll,
            },
        }
    }

    /// The settled star turned a further `turn` whole turns, as the star does while Sigil works.
    /// The opening's own turn is left alone.
    pub fn spun(mut self, turn: f32) -> Pose {
        if self.extended && turn != 0.0 {
            self.star.turn += turn;
        }
        self
    }

    /// `elapsed` into the close. While the rows fold the plate keeps its settled layout, and the
    /// caller drops the rows. Then the opening runs backwards to its first frame.
    fn closing(elapsed: f32) -> Pose {
        if elapsed < FOLD {
            return Pose::SETTLED;
        }
        let back = ((elapsed - FOLD) / UNROLL).clamp(0.0, 1.0);
        Pose::at(REST_AT * (1.0 - back))
    }

    /// Lays `plate`, the settled panel, out as this frame's opening. Before stage 4 it is
    /// a clipped window onto the settled panel, as the design's `.content` inside `#shell`, and
    /// the star rides above it, outside the clip. Extended, the shell is the settled panel's own
    /// size and the plate sits in it as it did before the opening, so `below` grows the window.
    ///
    /// The tree is the same shape in every pose, so the field keeps its focus through the snap
    /// and no element mounts or leaves when the plate lands.
    ///
    /// Until the panel settles the star lets presses through to whatever is under it.
    pub fn apply(self, plate: El, button: fn(El) -> El, reveal: &Live<f32>) -> El {
        let owned = |e: El| e.transition(Transition::none()).motion(Spring::NONE);
        let s = self.shell;
        let left = (WIDTH - s.width) / 2.0;

        let extend = if self.extended { EXTEND } else { Spring::NONE };
        // The plate's descendants keep Rune's own layout spring, as they had before the opening.
        let plate = plate
            .transition(Transition::none())
            .motion(Spring::DEFAULT)
            .opacity(self.field)
            .opacity_motion(Anim::INSTANT);
        let rim = el()
            .key("rim")
            .transition(Transition::none())
            .motion(extend)
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .border(1.0, PLATE_EDGE.into())
            .radius(s.radius);
        let shell = col()
            .key("shell")
            .transition(Transition::none())
            .motion(extend)
            .fill(PLATE.into())
            .radius(s.radius)
            .clip_rounded(s.radius)
            .opacity(s.opacity)
            .opacity_motion(Anim::INSTANT);
        let shell = if self.extended {
            shell.child(plate.offset(0.0, 0.0).offset_motion(Anim::INSTANT))
        } else {
            let plate = plate
                .absolute(0.0, 0.0)
                .offset(-left, -s.top)
                .offset_motion(Anim::INSTANT);
            shell
                .absolute(left, s.top)
                .size(s.width, s.height)
                .child(plate)
        };

        let star = el()
            .key("star")
            .absolute(self.star.left, MARK_TOP)
            .size(badge::SIZE, badge::SIZE)
            .opacity(self.star.opacity)
            .opacity_motion(Anim::INSTANT)
            .scale(self.star.scale)
            .scale_motion(Anim::INSTANT);
        let star = if self.extended {
            button(star)
        } else {
            star.inert()
        };
        let fill = owned(
            badge::star_fill(self.star.turn)
                .key("star-fill")
                .absolute(badge::FILL_CLIP_BLEED, badge::FILL_CLIP_BLEED),
        )
        .inert()
        .opacity_motion(Anim::INSTANT);
        // Only the circular clip changes size. The fill and outline always share one pose.
        let enter = Curve::tween_proportional(STAR_FILL_ENTER_SECS, Easing::EASE_OUT);
        let exit = Curve::tween_proportional(STAR_FILL_EXIT_SECS, Easing::EASE_OUT);
        let fill_clip = owned(
            el().key("star-fill-clip")
                .inert()
                .pixel_snap(false)
                .absolute(-badge::FILL_CLIP_BLEED, -badge::FILL_CLIP_BLEED)
                .size(badge::FILL_CLIP_SIZE, badge::FILL_CLIP_SIZE)
                .clip_rounded(badge::FILL_CLIP_RADIUS)
                .live_w_frac(reveal.smooth_with(enter).rest_with(exit))
                .live_h_frac(reveal.smooth_with(enter).rest_with(exit)),
        )
        .child(fill);
        let outline =
            owned(badge::star(self.star.drawn, self.star.turn).key("star-outline")).inert();
        let star = owned(star).child(fill_clip).child(outline);

        // The window is as tall as the root's in-flow children, and the shell is out of flow
        // until it lands, so a strut keeps the window at the settled field row meanwhile.
        let strut = el()
            .key("strut")
            .h(if self.extended { 0.0 } else { FIELD_ROW })
            .motion(Spring::NONE);
        owned(col().key("stage").w(WIDTH))
            .child(strut)
            .child(shell.child(rim))
            .child(star)
    }
}

pub fn pose(state: &OpeningState, now: Instant) -> Pose {
    if let Some(since) = state.closing {
        return Pose::closing(now.saturating_duration_since(since).as_secs_f32());
    }
    if state.snapped {
        Pose::SETTLED
    } else {
        Pose::at(state.elapsed(now))
    }
}

/// The field row's inset holds this, so the text keeps its distance from the star. The star
/// itself is `apply`'s, because it fades and moves on its own clock, and a child of the field row
/// would fade with the row.
pub fn badge(_state: &OpeningState, _now: Instant) -> Option<El> {
    Some(el().key("badge"))
}

/// Whether a dismiss plays the close, or hides at once.
pub fn animates() -> bool {
    !reduces_motion()
}

fn env_reduce_motion(val: Option<&std::ffi::OsStr>) -> Option<bool> {
    match val.and_then(|v| v.to_str()) {
        Some("1") => Some(true),
        Some("0") => Some(false),
        _ => None,
    }
}

/// `defaults` and the `SIGIL_REDUCE_MOTION` (`1` or `0`) override, which headless runs use.
fn reduces_motion() -> bool {
    if let Some(override_on) = env_reduce_motion(std::env::var_os("SIGIL_REDUCE_MOTION").as_deref())
    {
        return override_on;
    }
    // Unit tests drive the animated opening directly and test reduced motion through
    // `OpeningState::new(_, true)`, so they must not inherit the host Mac's Accessibility
    // setting (for example, GitHub Actions macOS runners have Reduce Motion enabled).
    if cfg!(test) {
        return false;
    }
    sigil_mac::reduce_motion()
}

#[cfg(test)]
#[path = "opening_tests.rs"]
mod tests;
