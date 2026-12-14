//! The Notes Summary: a calm 3-column briefing across the full 680 pt content width.
//!
//! Top bar: deterministic headline on the left, `as of HH:MM` on the right.
//! Main table: stream name (172 pt) | short gist (flex) | ball & due (right-aligned).
//! Below: Landed wraps as needed, then Earlier thoughts lists resting threads one per row,
//! followed by the collapsed Parked band. All three scroll with the streams.
//!
//! Clicking a stream (`▸`) expands its threads inline under the gist column. Clicking a thread
//! picks it and reveals its detail (next step + note span). Earlier thoughts shows the picked
//! thread's actions below its title. Hovering a thread cross-fades the right-hand meta into
//! `edit · done · drop · notes` without shifting layout.

use rune::{Color, El, ScrollSpec, TextStyle, Tx, col, el, row, spacer, text};
use sigil::ui::tokens::{FONT_FEATURES, INK, INK_2, INK_3, ORANGE, Rgb, SEG, SEG_ON};

use super::Host;
use super::below::empty_line;
use super::list_row::{self, PICK_PAD};
use super::tabs::{TabsState, summary_pick_key};
use crate::summary::view::{Brief, Published, StreamRow, SummaryPick, ThreadRow};
use crate::summary::{CloseKind, ThreadId};
use ribbons::{landed_ribbon, parked_band, resting_ribbon};

mod ribbons;

const NAME_WIDTH: f32 = 172.0;
const COL_GAP: f32 = 12.0;
const META_WIDTH: f32 = 156.0;
/// Between a stream's name, its chevron and its collapsed thread count.
const NAME_GAP: f32 = 6.0;
const RIBBON_LABEL: f32 = 68.0;
const EDGE_FADE: f32 = 24.0;
const RADIUS: f32 = 7.0;
const ACTION_PAD: f32 = 4.0;

const HEAD_TYPE: TextStyle = TextStyle::new(13.5, 400.0).lh(20.0).features(FONT_FEATURES);
const AS_OF_TYPE: TextStyle = TextStyle::new(12.5, 400.0)
    .lh(20.0)
    .features("'cv11' 1, 'ss01' 1, 'tnum' 1");
const NAME_TYPE: TextStyle = TextStyle::new(15.0, 400.0).lh(22.0).features(FONT_FEATURES);
const GIST_TYPE: TextStyle = TextStyle::new(14.5, 400.0).lh(22.0).features(FONT_FEATURES);
const META_TYPE: TextStyle = TextStyle::new(13.5, 400.0).lh(22.0).features(FONT_FEATURES);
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
        let line = row().key("summary-status").mb(5.).child(
            text("Summary couldn’t refresh · Settings")
                .font(DETAIL_TYPE)
                .color(INK_2.into()),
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
        .center_y()
        .child(
            text(headline.to_owned())
                .key("label")
                .font(HEAD_TYPE)
                .color(INK_2.into())
                .truncate()
                .grow(1.0)
                .shrink(),
        )
        .children(as_of.map(|at| {
            text(format!("as of {at}"))
                .key("as-of")
                .font(AS_OF_TYPE)
                .color(INK_3.into())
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
        sections = sections.child(waiting_block(brief));
    }

    for (at, stream) in brief.streams.iter().enumerate() {
        sections = sections.child(stream_block(state, at, stream));
    }

    if !brief.landed.is_empty() {
        sections = sections.child(landed_ribbon(brief));
    }

    if !brief.resting.is_empty() {
        sections = sections.child(resting_ribbon(state, brief));
    }

    if !brief.parked.is_empty() {
        sections = sections.child(parked_band(state, brief));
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
            row()
                .key(format!("summary-waiting-{at}"))
                .w_full()
                .px(PICK_PAD)
                .py(4.0)
                .child(text(name.clone()).font(GIST_TYPE).color(INK.into()))
                .child(
                    text(" is waiting on you.")
                        .font(GIST_TYPE)
                        .color(ORANGE.into()),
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
    let fill = if picked {
        SEG.into()
    } else {
        Color::TRANSPARENT
    };
    let name_ink = if stream.yours { INK } else { INK_2 };
    let meta_ink = if stream.yours { INK } else { INK_3 };

    let header = row()
        .key(summary_pick_key(SummaryPick::Stream(sid)))
        .w_full()
        .px(PICK_PAD)
        .py(5.0)
        .gap(COL_GAP)
        .center_y()
        .radius(RADIUS)
        .fill(fill)
        .hover(if picked {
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
        .child(stream_name(at, stream, name_ink, expanded))
        .child(
            text(if expanded && !stream.gist.is_empty() {
                stream.gist.clone()
            } else {
                latest(state, stream).unwrap_or(&stream.gist).to_owned()
            })
            .key(format!("summary-gist-{at}"))
            .font(GIST_TYPE)
            .color(INK_2.into())
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .truncate(),
        )
        .child(
            row().w(META_WIDTH).center_y().child(spacer()).child(
                text(stream.meta.clone())
                    .key(format!("summary-meta-{at}"))
                    .font(META_TYPE)
                    .color(meta_ink.into())
                    .truncate(),
            ),
        );

    if !expanded || stream.threads.is_empty() {
        return header;
    }

    col()
        .key(format!("stream-group-{sid}"))
        .child(header)
        .child(
            col().pl(NAME_WIDTH + COL_GAP).pb(4.0).gap(1.0).children(
                stream
                    .threads
                    .iter()
                    .enumerate()
                    .map(|(idx, thread)| nested_thread_row(state, at, idx, thread)),
            ),
        )
}

/// The name column of a stream that opens: its name, a chevron, and while it is closed how many
/// threads it holds.
fn stream_name(at: usize, stream: &StreamRow, ink: Rgb, expanded: bool) -> El {
    let count = stream.threads.len();
    let quiet =
        |words: String, key: String| text(words).key(key).font(META_TYPE).color(INK_3.into());
    let chevron = (count > 0).then(|| {
        let glyph = if expanded { "▾" } else { "▸" };
        quiet(glyph.to_owned(), format!("summary-chevron-{at}"))
    });
    let held = (!expanded && count > 1)
        .then(|| quiet(format!("· {count}"), format!("summary-count-{at}")));
    row()
        .w(NAME_WIDTH)
        .gap(NAME_GAP)
        .center_y()
        .child(
            text(stream.name.clone())
                .key(format!("summary-stream-{at}"))
                .font(NAME_TYPE)
                .color(ink.into())
                .shrink()
                .min_w(0.0)
                .truncate(),
        )
        .children(chevron)
        .children(held)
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
    let top = row()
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
            text(latest(state, stream).unwrap_or(&stream.gist).to_owned())
                .key(format!("summary-gist-{at}"))
                .font(GIST_TYPE)
                .color(INK_2.into())
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .truncate(),
        )
        .child(thread_right_slot(thread, &meta_text, meta_ink, closed));

    let detail = (picked && !thread.detail.is_empty()).then(|| {
        text(thread.detail.clone())
            .key("detail")
            .font(DETAIL_TYPE)
            .color(INK_2.into())
            .wrap()
            .mt(2.0)
    });

    col()
        .key(summary_pick_key(SummaryPick::Thread(tid)))
        .w_full()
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

fn nested_thread_row(state: &TabsState, stream_at: usize, idx: usize, thread: &ThreadRow) -> El {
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

    let double_capture = thread.latest_capture.clone();
    let top = row()
        .w_full()
        .gap(COL_GAP)
        .center_y()
        .child(
            text(thread.title.clone())
                .key(format!("summary-thread-{stream_at}-{idx}"))
                .font(GIST_TYPE)
                .color(title_ink.into())
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .truncate(),
        )
        .child(thread_right_slot(thread, &meta_text, meta_ink, closed));

    let detail = (picked && !thread.detail.is_empty()).then(|| {
        text(thread.detail.clone())
            .key("detail")
            .font(DETAIL_TYPE)
            .color(INK_2.into())
            .wrap()
            .mt(2.0)
    });

    col()
        .key(summary_pick_key(SummaryPick::Thread(tid)))
        .w_full()
        .px(PICK_PAD)
        .py(3.0)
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

fn thread_right_slot(thread: &ThreadRow, meta_text: &str, meta_ink: Rgb, closed: bool) -> El {
    let meta_layer = row()
        .absolute(0.0, 0.0)
        .w(META_WIDTH)
        .h(22.0)
        .center_y()
        .group_opacity(1.0, 0.0)
        .child(spacer())
        .child(
            text(meta_text.to_owned())
                .key("meta")
                .font(META_TYPE)
                .color(meta_ink.into())
                .truncate(),
        );

    let actions_layer = row()
        .absolute(0.0, 0.0)
        .w(META_WIDTH)
        .h(22.0)
        .center_y()
        .gap(2.0)
        .group_opacity(0.0, 1.0)
        .child(spacer())
        .children(thread_actions(thread, closed));

    el().w(META_WIDTH)
        .h(22.0)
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
