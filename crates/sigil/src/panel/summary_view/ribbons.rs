//! What sits under the streams: the Landed and Resting ribbons, the Parked band, and the hint
//! about a blank `context.md`.

use rune::{Color, El, Tx, col, row, text};
use sigil::ui::tokens::{INK_2, INK_3, SEG, SEG_ON};

use super::{
    ACTION_PAD, COL_GAP, DETAIL_TYPE, Host, PICK_PAD, RADIUS, RIBBON_LABEL, RIBBON_TYPE,
    closed_word, stream_block, thread_actions,
};
use crate::panel::tabs::{TabsState, summary_pick_key};
use crate::summary::view::{Brief, SummaryPick, ThreadRow};

pub(super) fn landed_ribbon(brief: &Brief) -> El {
    let summary = brief
        .landed
        .iter()
        .map(|item| item.title.as_str())
        .collect::<Vec<_>>()
        .join(" · ");
    row()
        .key("summary-landed")
        .w_full()
        .mt(8.0)
        .px(PICK_PAD)
        .py(2.0)
        .gap(COL_GAP)
        .center_y()
        .child(
            text("Landed")
                .key("summary-landed-label")
                .font(RIBBON_TYPE)
                .color(INK_3.into())
                .w(RIBBON_LABEL),
        )
        .child(
            text(summary)
                .key("summary-landed-0")
                .font(RIBBON_TYPE)
                .color(INK_3.into())
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .truncate(),
        )
}

pub(super) fn resting_ribbon(state: &TabsState, brief: &Brief) -> El {
    let items = brief.resting.iter().enumerate().map(|(at, thread)| {
        let tid = thread.id;
        let word = closed_word(state, tid);
        let picked = state.picked_summary_item() == Some(SummaryPick::Thread(tid));
        let fill = if picked {
            SEG.into()
        } else {
            Color::TRANSPARENT
        };
        let words = match word {
            Some(word) => format!("{} · {word}", thread.title),
            None => thread.title.clone(),
        };
        row()
            .key(summary_pick_key(SummaryPick::Thread(tid)))
            .px(6.0)
            .py(1.0)
            .radius(5.0)
            .fill(fill)
            .hover(if picked {
                SEG_ON.into()
            } else {
                Color::WHITE.alpha(0.025)
            })
            .cursor(rune::Cursor::Pointer)
            .focusable(false)
            .preserve_focus_on_press(true)
            .on_press_tx(move |host: &mut Host, tx: &mut Tx| {
                let effects = host.panel.press_summary_thread(tid);
                host.run(effects, tx);
                tx.focus("field", false);
            })
            .child(
                text(words)
                    .key(format!("summary-resting-{at}"))
                    .font(RIBBON_TYPE)
                    .color(if picked { INK_2 } else { INK_3 }.into())
                    .truncate(),
            )
    });
    let detail = brief
        .resting
        .iter()
        .find(|thread| state.picked_summary_item() == Some(SummaryPick::Thread(thread.id)))
        .map(|thread| resting_detail(thread, state.today_summary.closed(thread.id)));
    let ribbon = row()
        .key("summary-resting")
        .w_full()
        .mt(2.0)
        .px(PICK_PAD)
        .py(2.0)
        .gap(COL_GAP)
        .center_y()
        .child(
            text("Resting")
                .key("summary-resting-label")
                .font(RIBBON_TYPE)
                .color(INK_3.into())
                .w(RIBBON_LABEL),
        )
        .child(row().grow(1.0).shrink().min_w(0.0).gap(4.0).children(items));
    col().w_full().child(ribbon).children(detail)
}

/// What a picked Resting chip opens under the ribbon: its detail and what can be done with it.
fn resting_detail(thread: &ThreadRow, closed: bool) -> El {
    let detail = (!thread.detail.is_empty()).then(|| {
        text(thread.detail.clone())
            .key("detail")
            .font(DETAIL_TYPE)
            .color(INK_2.into())
            .wrap()
    });
    col()
        .key("resting-detail")
        .w_full()
        .pl(PICK_PAD + RIBBON_LABEL + COL_GAP)
        .pr(PICK_PAD)
        .pb(2.0)
        .gap(2.0)
        .children(detail)
        .child(
            row()
                .gap(2.0)
                .ml(-ACTION_PAD)
                .children(thread_actions(thread, closed)),
        )
}

/// The streams set aside: their names on one line, and a press shows them.
pub(super) fn parked_band(state: &TabsState, brief: &Brief) -> El {
    let names = brief
        .parked
        .iter()
        .map(|stream| stream.name.as_str())
        .collect::<Vec<_>>()
        .join(" · ");
    let glyph = if state.parked_open { "▾" } else { "▸" };
    let words = if state.parked_open {
        glyph.to_owned()
    } else {
        format!("{names} {glyph}")
    };
    let band = row()
        .key("summary-parked")
        .w_full()
        .mt(2.0)
        .px(PICK_PAD)
        .py(2.0)
        .gap(COL_GAP)
        .center_y()
        .radius(RADIUS)
        .hover(Color::WHITE.alpha(0.025))
        .cursor(rune::Cursor::Pointer)
        .focusable(false)
        .preserve_focus_on_press(true)
        .on_press_tx(|host: &mut Host, tx: &mut Tx| {
            let effects = host.panel.toggle_parked_streams();
            host.run(effects, tx);
            tx.focus("field", false);
        })
        .child(
            text("Parked")
                .key("summary-parked-label")
                .font(RIBBON_TYPE)
                .color(INK_3.into())
                .w(RIBBON_LABEL),
        )
        .child(
            text(words)
                .key("summary-parked-names")
                .font(RIBBON_TYPE)
                .color(INK_3.into())
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .truncate(),
        );
    // Rows count on from the active streams, so their keys stay apart.
    let streams = state.parked_open.then(|| {
        col().key("summary-parked-streams").gap(2.0).children(
            brief
                .parked
                .iter()
                .enumerate()
                .map(|(at, stream)| stream_block(state, brief.streams.len() + at, stream)),
        )
    });
    col().w_full().child(band).children(streams)
}

pub(super) fn context_hint() -> El {
    row()
        .key("context-hint")
        .role("button")
        .mt(6.0)
        .py(2.0)
        .radius(RADIUS)
        .hover(Color::WHITE.alpha(0.025))
        .cursor(rune::Cursor::Pointer)
        .focusable(false)
        .preserve_focus_on_press(true)
        .on_press_tx(|host: &mut Host, tx: &mut Tx| {
            let effects = host.panel.open_context();
            host.run(effects, tx);
            tx.focus("field", false);
        })
        .child(
            text("Add your projects in context.md for sharper streams")
                .key("context-hint-text")
                .font(RIBBON_TYPE)
                .color(INK_3.into()),
        )
}
