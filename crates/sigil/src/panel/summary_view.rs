//! The Notes Summary: a calm 3-column briefing across the full 680 pt content width.
//!
//! Top bar: deterministic headline on the left, `as of HH:MM` on the right.
//! Main table: stream name (132 pt) | short gist (flex) | ball & due (right-aligned).
//! Below: Landed wraps as needed, then Earlier thoughts lists resting threads one per row,
//! followed by the collapsed Parked band. All three scroll with the streams.
//!
//! Clicking a stream (`▸`) expands its threads under a thin orange rail (`10 pt` from left, flush
//! below the open header) with a `14 pt` inset, `40 pt` local `HH:MM` capture time, `12 pt` gap,
//! and full-wrapping titles. Clicking a thread picks it and reveals its detail (next step + note
//! span); the open stream header keeps its rounded fill while a child is picked. Earlier thoughts
//! shows the picked thread's actions below its title. Hovering a thread cross-fades the right-hand
//! meta into `edit · done · drop · notes` without shifting layout.

use rune::{
    Anim, Color, El, ScrollSpec, Span, Spring, TextStyle, Transition, Tx, col, el, rich, row,
    spacer, text,
};
use sigil::ui::tokens::{FONT_FEATURES, INK, INK_2, INK_3, ORANGE, Rgb, SEG, SEG_ON};

use super::Host;
use super::below::empty_line;
use super::list_row::{self, PICK_PAD};
use super::tabs::{TabsState, summary_pick_key};
use crate::summary::view::{Brief, Published, StreamRow, SummaryPick, ThreadRow};
use crate::summary::{CloseKind, ThreadId};
use ribbons::{landed_ribbon, parked_band, resting_ribbon};

mod ribbons;

const NAME_WIDTH: f32 = 132.0;
const COL_GAP: f32 = 12.0;
/// Wide enough to hold `edit · done · drop · notes` without clipping.
const META_WIDTH: f32 = 176.0;
/// Between a stream's name, its chevron and its thread count.
const NAME_GAP: f32 = 6.0;
/// Expanded stream rail offset from the header's left edge, and its line width.
const RAIL_LEFT: f32 = 10.0;
const RAIL_WIDTH: f32 = 1.0;
/// Inset from the orange rail to the nested thread's timestamp column.
const CHILD_INSET: f32 = 14.0;
const TIME_WIDTH: f32 = 40.0;
const STREAM_LINE: f32 = 22.0;
const THREAD_LINE: f32 = 20.0;
const CHILD_ROW_PAD_Y: f32 = 2.0;
const RIBBON_LABEL: f32 = 68.0;
const EDGE_FADE: f32 = 24.0;
const RADIUS: f32 = 7.0;
const ACTION_PAD: f32 = 4.0;
const TABULAR_FEATURES: &str = "'cv11' 1, 'ss01' 1, 'tnum' 1";
/// Softer title and timestamp inks for nested threads under an expanded stream.
const CHILD_INK: Rgb = Rgb(0xb8b8b8);
const CHILD_TIME_INK: Rgb = Rgb(0x767676);

const HEAD_TYPE: TextStyle = TextStyle::new(13.5, 400.0).lh(20.0).features(FONT_FEATURES);
const AS_OF_TYPE: TextStyle = TextStyle::new(12.5, 400.0)
    .lh(20.0)
    .features(TABULAR_FEATURES);
const NAME_TYPE: TextStyle = TextStyle::new(15.0, 400.0)
    .lh(STREAM_LINE)
    .features(FONT_FEATURES);
const GIST_TYPE: TextStyle = TextStyle::new(14.5, 400.0)
    .lh(STREAM_LINE)
    .features(FONT_FEATURES);
const META_TYPE: TextStyle = TextStyle::new(13.5, 400.0)
    .lh(STREAM_LINE)
    .features(FONT_FEATURES);
const THREAD_TYPE: TextStyle = TextStyle::new(13.5, 400.0)
    .lh(THREAD_LINE)
    .features(FONT_FEATURES);
const THREAD_META_TYPE: TextStyle = TextStyle::new(13.0, 400.0)
    .lh(THREAD_LINE)
    .features(FONT_FEATURES);
const TIME_TYPE: TextStyle = TextStyle::new(12.5, 400.0)
    .lh(THREAD_LINE)
    .features(TABULAR_FEATURES);
const DETAIL_TYPE: TextStyle = TextStyle::new(13.0, 400.0).lh(18.0).features(FONT_FEATURES);
const RIBBON_TYPE: TextStyle = TextStyle::new(13.0, 400.0).lh(20.0).features(FONT_FEATURES);
const ACTION_TYPE: TextStyle = TextStyle::new(13.0, 400.0).lh(18.0).features(FONT_FEATURES);

pub fn body(state: &TabsState) -> El {
    if state.reading_now() {
        return super::reading::body(state);
    }
    let back = state.reading.projects.then(|| {
        super::history::button("thoughts", "‹  Back to thoughts", |host, _| {
            if !host.panel.holds_note() {
                host.panel.tabs.show_projects(false);
            }
        })
        .mb(8.)
    });
    let hint = state
        .today_summary
        .context_blank()
        .then(ribbons::context_hint);
    let summary = &state.today_summary;
    let status = (summary.enabled() && summary.failed()).then(|| {
        let line = row().key("summary-status").w_full().mb(5.).child(
            text("Summary couldn’t refresh · Settings")
                .font(DETAIL_TYPE)
                .color(INK_2.into())
                .shrink()
                .min_w(0.0)
                .wrap_anywhere(),
        );
        line.role("button")
            .cursor(rune::Cursor::Pointer)
            .focusable(false)
            .on_press(|host: &mut Host, tx: &mut Tx| {
                let effects = host.panel.select_tab(super::tabs::Tab::Settings);
                host.run(effects, tx);
                tx.focus("field", false);
            })
    });
    col()
        .children(back)
        .children(status)
        .child(self::summary(state))
        .children(hint)
}

fn summary(state: &TabsState) -> El {
    let summary = &state.today_summary;
    let published = summary.published();
    match published {
        _ if !summary.enabled() => col()
            .key("summary")
            .child(headline_bar("Where things stand", None))
            .child(empty_line("Your recent thoughts will appear here.")),
        Some(published) if !published.brief.is_empty() => brief_view(state, published),
        _ if summary.failed() => col().key("summary").child(headline_bar(
            "Where things stand",
            published.and_then(|p| p.panel_date.as_deref()),
        )),
        Some(published) => col()
            .key("summary")
            .child(headline_bar(
                "Where things stand",
                published.panel_date.as_deref(),
            ))
            .child(empty_line("Nothing open")),
        None => col()
            .key("summary")
            .child(headline_bar("Where things stand", None))
            .child(empty_line("Nothing yet")),
    }
}

fn headline_bar(headline: &str, as_of: Option<&str>) -> El {
    row()
        .key("headline")
        .w_full()
        .mb(10.0)
        .gap(COL_GAP)
        .items_start()
        .child(
            text(headline.to_owned())
                .key("label")
                .font(HEAD_TYPE)
                .color(INK_2.into())
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .wrap_anywhere(),
        )
        .children(as_of.map(|at| {
            row().max_w(260.0).child(
                text(format!("as of {at}"))
                    .key("as-of")
                    .font(AS_OF_TYPE)
                    .color(INK_3.into())
                    .shrink()
                    .min_w(0.0)
                    .truncate(),
            )
        }))
}

fn brief_view(state: &TabsState, published: &Published) -> El {
    let date = published
        .panel_date
        .as_ref()
        .map(|date| match state.pending_captures {
            0 => date.clone(),
            1 => format!("{date} · 1 newer note"),
            n => format!("{date} · {n} newer notes"),
        });
    let brief = &published.brief;
    let mut sections = col()
        .key("sections")
        .max_h(list_row::MAX_HEIGHT)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_edge_fade(EDGE_FADE)
        .scroll_margin(EDGE_FADE)
        .ml(-PICK_PAD)
        .mr(-PICK_PAD)
        .px(PICK_PAD)
        .gap(2.0);

    if !brief.waiting.is_empty() {
        sections = sections.child(waiting_block(brief).frame_motion(Anim::INSTANT));
    }

    for (at, stream) in brief.streams.iter().enumerate() {
        sections = sections.child(stream_block(state, at, stream));
    }

    if !brief.landed.is_empty() {
        sections = sections.child(landed_ribbon(brief).frame_motion(Anim::INSTANT));
    }

    if !brief.resting.is_empty() {
        sections = sections.child(resting_ribbon(state, brief).frame_motion(Anim::INSTANT));
    }

    if !brief.parked.is_empty() {
        sections = sections.child(parked_band(state, brief).frame_motion(Anim::INSTANT));
    }

    col()
        .key("summary")
        .child(headline_bar(&brief.headline, date.as_deref()))
        .child(sections)
}

fn waiting_block(brief: &Brief) -> El {
    col()
        .key("summary-waiting")
        .mb(6.0)
        .gap(2.0)
        .children(brief.waiting.iter().enumerate().map(|(at, name)| {
            let suffix = " is waiting on you.";
            let words = format!("{name}{suffix}");
            let spans = vec![
                Span::new(0, name.len()).color(INK.into()),
                Span::new(name.len(), words.len()).color(ORANGE.into()),
            ];
            row()
                .key(format!("summary-waiting-{at}"))
                .w_full()
                .px(PICK_PAD)
                .py(4.0)
                .child(
                    rich(words, spans)
                        .font(GIST_TYPE)
                        .color(INK.into())
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .wrap_anywhere(),
                )
        }))
}

fn latest<'a>(state: &'a TabsState, stream: &StreamRow) -> Option<&'a str> {
    stream
        .threads
        .iter()
        .chain(stream.standalone.iter())
        .filter_map(|t| state.notes.capture(t.latest_capture.as_ref()?))
        .max_by_key(|c| c.created)
        .map(|c| c.title.as_str())
}

fn stream_block(state: &TabsState, at: usize, stream: &StreamRow) -> El {
    if let Some(standalone) = &stream.standalone {
        return standalone_row(state, at, stream, standalone);
    }
    let Some(sid) = stream.stream else {
        return el();
    };
    let picked = state.picked_summary_item() == Some(SummaryPick::Stream(sid));
    let expanded = state.expanded_stream == Some(sid);
    let active = picked || expanded;
    let fill = if active {
        SEG.into()
    } else {
        Color::TRANSPARENT
    };
    let name_ink = if stream.yours { INK } else { INK_2 };
    let meta_ink = if stream.yours { INK } else { INK_3 };

    let gist_words = if expanded && !stream.gist.is_empty() {
        stream.gist.clone()
    } else {
        latest(state, stream).unwrap_or(&stream.gist).to_owned()
    };
    let gist = text(gist_words)
        .key(format!("summary-gist-{at}"))
        .font(GIST_TYPE)
        .color(INK_2.into())
        .grow(1.0)
        .shrink()
        .min_w(0.0);
    let gist = if active {
        gist.wrap_anywhere()
    } else {
        gist.truncate()
    };

    let meta = (!stream.meta.is_empty()).then(|| {
        let label = text(stream.meta.clone())
            .key(format!("summary-meta-{at}"))
            .font(META_TYPE)
            .color(meta_ink.into())
            .shrink()
            .min_w(0.0);
        let label = if active {
            label.wrap_anywhere()
        } else {
            label.truncate()
        };
        row().max_w(META_WIDTH).items_start().child(label)
    });

    let header = row()
        .key(summary_pick_key(SummaryPick::Stream(sid)))
        .w_full()
        .frame_motion(Anim::INSTANT)
        .px(PICK_PAD)
        .py(5.0)
        .gap(COL_GAP)
        .items_start()
        .radius(RADIUS)
        .fill(fill)
        .hover(if active {
            SEG_ON.into()
        } else {
            Color::WHITE.alpha(0.025)
        })
        .cursor(rune::Cursor::Pointer)
        .focusable(false)
        .preserve_focus_on_press(true)
        .on_press(move |host: &mut Host, tx: &mut Tx| {
            let effects = host.panel.press_summary_stream(sid);
            host.run(effects, tx);
            tx.focus("field", false);
        })
        .child(stream_name(at, stream, name_ink, expanded, active))
        .child(gist)
        .children(meta);

    let threads = (expanded && !stream.threads.is_empty()).then(|| {
        let has_times = stream
            .threads
            .iter()
            .any(|thread| thread.latest_capture_at.is_some());
        col()
            .key(format!("stream-threads-{sid}"))
            .frame_motion(Anim::INSTANT)
            .transition(Transition::opacity())
            .transition_motion(Spring::new(0.18, 0.0), Anim::INSTANT)
            .ml(RAIL_LEFT)
            .pl(CHILD_INSET - PICK_PAD)
            .mb(4.0)
            .gap(1.0)
            .border_sides([0.0, 0.0, 0.0, RAIL_WIDTH], ORANGE.into())
            .children(
                stream
                    .threads
                    .iter()
                    .enumerate()
                    .map(|(idx, thread)| nested_thread_row(state, at, idx, thread, has_times)),
            )
    });

    col()
        .key(format!("stream-group-{sid}"))
        .w_full()
        .frame_motion(Anim::INSTANT)
        .child(header)
        .children(threads)
}

/// The name column of a stream that opens: its name, a chevron (orange when open), and its
/// muted thread count (retained while open).
fn stream_name(at: usize, stream: &StreamRow, ink: Rgb, expanded: bool, wrap: bool) -> El {
    let count = stream.threads.len();
    let chevron = (count > 0).then(|| {
        let glyph = if expanded { "▾" } else { "▸" };
        let color = if expanded { ORANGE } else { INK_3 };
        text(glyph.to_owned())
            .key(format!("summary-chevron-{at}"))
            .font(META_TYPE)
            .color(color.into())
    });
    let held = (count > 1).then(|| {
        text(format!("· {count}"))
            .key(format!("summary-count-{at}"))
            .font(META_TYPE)
            .color(INK_3.into())
    });
    let name = text(stream.name.clone())
        .key(format!("summary-stream-{at}"))
        .font(NAME_TYPE)
        .color(ink.into())
        .shrink()
        .min_w(0.0);
    let name = if wrap {
        name.wrap_anywhere()
    } else {
        name.truncate()
    };
    row()
        .w(NAME_WIDTH)
        .gap(NAME_GAP)
        .items_start()
        .child(name)
        .children(chevron)
        .children(held)
}

fn capture_time(at: Option<jiff::Timestamp>) -> Option<String> {
    let local = at?.to_zoned(jiff::tz::TimeZone::system());
    Some(format!("{:02}:{:02}", local.hour(), local.minute()))
}

/// What the right column says for a thread, which a close by the user takes over at once.
fn closed_word(state: &TabsState, thread: ThreadId) -> Option<&'static str> {
    state
        .today_summary
        .close_kind(thread)
        .map(|kind| match kind {
            CloseKind::Done => "done",
            CloseKind::Dropped => "dropped",
        })
}

fn standalone_row(state: &TabsState, at: usize, stream: &StreamRow, thread: &ThreadRow) -> El {
    let tid = thread.id;
    let word = closed_word(state, tid);
    let closed = word.is_some();
    let picked = state.picked_summary_item() == Some(SummaryPick::Thread(tid));
    let fill = if picked {
        SEG.into()
    } else {
        Color::TRANSPARENT
    };
    let name_ink = if closed {
        INK_3
    } else if thread.yours {
        INK
    } else {
        INK_2
    };
    let meta_text = word.map_or_else(|| thread.meta.clone(), str::to_owned);
    let meta_ink = if closed {
        INK_3
    } else if thread.yours {
        INK
    } else {
        INK_3
    };

    let click_id = tid;
    let double_capture = thread.latest_capture.clone();
    let gist_words = latest(state, stream).unwrap_or(&stream.gist);
    let right = thread_right_slot(thread, &meta_text, meta_ink, closed, STREAM_LINE, META_TYPE);
    let top = if picked {
        let gist = (!gist_words.is_empty()).then(|| {
            text(gist_words.to_owned())
                .key(format!("summary-gist-{at}"))
                .font(GIST_TYPE)
                .color(INK_2.into())
                .wrap_anywhere()
        });
        row()
            .w_full()
            .gap(COL_GAP)
            .items_start()
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(2.0)
                    .child(
                        text(stream.name.clone())
                            .key(format!("summary-stream-{at}"))
                            .font(NAME_TYPE)
                            .color(name_ink.into())
                            .wrap_anywhere(),
                    )
                    .children(gist),
            )
            .child(right)
    } else {
        row()
            .w_full()
            .gap(COL_GAP)
            .center_y()
            .child(
                text(stream.name.clone())
                    .key(format!("summary-stream-{at}"))
                    .font(NAME_TYPE)
                    .color(name_ink.into())
                    .w(NAME_WIDTH)
                    .truncate(),
            )
            .child(
                text(gist_words.to_owned())
                    .key(format!("summary-gist-{at}"))
                    .font(GIST_TYPE)
                    .color(INK_2.into())
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .truncate(),
            )
            .child(right)
    };

    let detail = (picked && !thread.detail.is_empty()).then(|| {
        text(thread.detail.clone())
            .key("detail")
            .font(DETAIL_TYPE)
            .color(INK_2.into())
            .wrap_anywhere()
            .mt(2.0)
            .transition(Transition::opacity())
            .transition_motion(Spring::new(0.18, 0.0), Anim::INSTANT)
    });

    col()
        .key(summary_pick_key(SummaryPick::Thread(tid)))
        .w_full()
        .frame_motion(Anim::INSTANT)
        .px(PICK_PAD)
        .py(5.0)
        .radius(RADIUS)
        .fill(fill)
        .hover_group()
        .hover(if picked {
            SEG_ON.into()
        } else {
            Color::WHITE.alpha(0.025)
        })
        .cursor(rune::Cursor::Pointer)
        .focusable(false)
        .preserve_focus_on_press(true)
        .on_press(move |host: &mut Host, tx: &mut Tx| {
            let effects = host.panel.press_summary_thread(click_id);
            host.run(effects, tx);
            tx.focus("field", false);
        })
        .on_double_press(move |host: &mut Host, tx: &mut Tx| {
            if let Some(key) = double_capture.clone() {
                let effects = host.panel.edit_summary_thread(key);
                host.run(effects, tx);
                tx.focus("field", false);
            }
        })
        .child(top)
        .children(detail)
}

fn nested_thread_row(
    state: &TabsState,
    stream_at: usize,
    idx: usize,
    thread: &ThreadRow,
    has_times: bool,
) -> El {
    let tid = thread.id;
    let word = closed_word(state, tid);
    let closed = word.is_some();
    let picked = state.picked_summary_item() == Some(SummaryPick::Thread(tid));
    let fill = if picked {
        SEG.into()
    } else {
        Color::TRANSPARENT
    };
    let title_ink = if closed {
        INK_3
    } else if picked {
        INK
    } else if thread.yours {
        CHILD_INK
    } else {
        INK_2
    };
    let meta_text = word.map_or_else(|| thread.meta.clone(), str::to_owned);
    let meta_ink = if closed {
        INK_3
    } else if thread.yours {
        INK
    } else {
        INK_3
    };

    let time_slot = has_times.then(|| match capture_time(thread.latest_capture_at) {
        Some(hhmm) => text(hhmm)
            .key(format!("summary-thread-time-{stream_at}-{idx}"))
            .font(TIME_TYPE)
            .color(CHILD_TIME_INK.into())
            .w(TIME_WIDTH),
        None => el().w(TIME_WIDTH).h(THREAD_LINE),
    });

    let double_capture = thread.latest_capture.clone();
    let top = row()
        .w_full()
        .gap(COL_GAP)
        .items_start()
        .children(time_slot)
        .child(
            text(thread.title.clone())
                .key(format!("summary-thread-{stream_at}-{idx}"))
                .font(THREAD_TYPE)
                .color(title_ink.into())
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .wrap_anywhere(),
        )
        .child(thread_right_slot(
            thread,
            &meta_text,
            meta_ink,
            closed,
            THREAD_LINE,
            THREAD_META_TYPE,
        ));

    let detail = (picked && !thread.detail.is_empty()).then(|| {
        let indent = if has_times { TIME_WIDTH + COL_GAP } else { 0.0 };
        col()
            .key("detail-box")
            .pl(indent)
            .mt(2.0)
            .transition(Transition::opacity())
            .transition_motion(Spring::new(0.18, 0.0), Anim::INSTANT)
            .child(
                text(thread.detail.clone())
                    .key("detail")
                    .font(DETAIL_TYPE)
                    .color(INK_2.into())
                    .wrap_anywhere(),
            )
    });

    col()
        .key(summary_pick_key(SummaryPick::Thread(tid)))
        .w_full()
        .frame_motion(Anim::INSTANT)
        .px(PICK_PAD)
        .py(CHILD_ROW_PAD_Y)
        .radius(RADIUS)
        .fill(fill)
        .hover_group()
        .hover(if picked {
            SEG_ON.into()
        } else {
            Color::WHITE.alpha(0.025)
        })
        .cursor(rune::Cursor::Pointer)
        .focusable(false)
        .preserve_focus_on_press(true)
        .on_press(move |host: &mut Host, tx: &mut Tx| {
            let effects = host.panel.press_summary_thread(tid);
            host.run(effects, tx);
            tx.focus("field", false);
        })
        .on_double_press(move |host: &mut Host, tx: &mut Tx| {
            if let Some(key) = double_capture.clone() {
                let effects = host.panel.edit_summary_thread(key);
                host.run(effects, tx);
                tx.focus("field", false);
            }
        })
        .child(top)
        .children(detail)
}

fn thread_right_slot(
    thread: &ThreadRow,
    meta_text: &str,
    meta_ink: Rgb,
    closed: bool,
    slot_height: f32,
    meta_style: TextStyle,
) -> El {
    let meta_layer = row()
        .absolute(0.0, 0.0)
        .w(META_WIDTH)
        .h(slot_height)
        .center_y()
        .group_opacity(1.0, 0.0)
        .child(spacer())
        .child(
            text(meta_text.to_owned())
                .key("meta")
                .font(meta_style)
                .color(meta_ink.into())
                .shrink()
                .min_w(0.0)
                .truncate(),
        );

    let actions_layer = row()
        .absolute(0.0, 0.0)
        .w(META_WIDTH)
        .h(slot_height)
        .center_y()
        .gap(2.0)
        .group_opacity(0.0, 1.0)
        .child(spacer())
        .children(thread_actions(thread, closed));

    el().w(META_WIDTH)
        .h(slot_height)
        .child(meta_layer)
        .child(actions_layer)
}

/// `edit · done · drop · notes`, as far as the thread has each. A closed thread is neither done
/// nor dropped again.
fn thread_actions(thread: &ThreadRow, closed: bool) -> Vec<El> {
    let edit = thread.latest_capture.clone().map(|key| {
        hover_action("edit", move |host: &mut Host, tx: &mut Tx| {
            let effects = host.panel.edit_summary_thread(key.clone());
            host.run(effects, tx);
            tx.focus("field", false);
        })
    });
    let id = thread.id;
    let close = |label, kind| {
        let title = thread.title.clone();
        hover_action(label, move |host: &mut Host, tx: &mut Tx| {
            let effects = match kind {
                CloseKind::Done => host.panel.close_summary_thread(id, title.clone()),
                CloseKind::Dropped => host.panel.drop_summary_thread(id, title.clone()),
            };
            host.run(effects, tx);
            tx.focus("field", false);
        })
    };
    let done = (!closed).then(|| close("done", CloseKind::Done));
    let dropped = (!closed).then(|| close("drop", CloseKind::Dropped));
    let notes = thread
        .latest_capture
        .clone()
        .zip(thread.latest_capture_at)
        .map(|(key, at)| {
            hover_action("notes", move |host: &mut Host, tx: &mut Tx| {
                let effects = host.panel.jump_summary_thread(key.clone(), at);
                host.run(effects, tx);
                tx.focus("field", false);
            })
        });
    [edit, done, dropped, notes].into_iter().flatten().collect()
}

fn hover_action(label: &'static str, press: impl Fn(&mut Host, &mut Tx) + 'static) -> El {
    row()
        .key(format!("action-{label}"))
        .role("button")
        .focusable(false)
        .preserve_focus_on_press(true)
        .px(ACTION_PAD)
        .py(1.0)
        .radius(5.0)
        .hover(Color::WHITE.alpha(0.05))
        .cursor(rune::Cursor::Pointer)
        .on_press(press)
        .child(text(label).font(ACTION_TYPE).color(INK_2.into()))
}
