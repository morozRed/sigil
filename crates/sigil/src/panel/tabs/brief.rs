use rune::{El, Latest, ScrollSpec, TextStyle, col, row, text};
use sigil::ui::tokens::{FONT_FEATURES, INK, INK_2, ORANGE};
use sigil_core::{NoteId, Paths};

use super::TabsState;
use crate::app::brief::{self, Snapshot};
use crate::panel::below::{empty_line, label};

const BODY_MAX: f32 = super::today::MAX_ROWS as f32 * super::today::ROW_HEIGHT;
const BODY_TYPE: TextStyle = TextStyle::new(14.5, 400.0).lh(20.0).features(FONT_FEATURES);

#[derive(Default)]
pub struct BriefTab {
    snapshot: Snapshot,
    latest: Latest<Snapshot>,
    marks: Latest<()>,
    paths: Option<Paths>,
    read_here: Option<NoteId>,
}

impl BriefTab {
    pub fn attach(&mut self, paths: Paths) {
        self.paths = Some(paths);
    }

    pub fn set_waker(&self, waker: rune::Waker) {
        self.latest.set_waker(waker);
    }

    pub fn request(&self) {
        if let Some(paths) = &self.paths {
            self.latest
                .request(paths.clone(), |paths| brief::load(&paths));
        }
    }

    pub fn take(&mut self) -> Option<bool> {
        let snapshot = self.latest.take()?;
        let changed = self.snapshot != snapshot;
        self.snapshot = snapshot;
        Some(changed)
    }

    pub fn summary(&self) -> &[String] {
        self.snapshot
            .today
            .as_ref()
            .map_or(&[], |brief| brief.summary.as_slice())
    }

    pub fn unread(&self) -> bool {
        self.snapshot.today.as_ref().is_some_and(|brief| {
            Some(brief.id) != self.snapshot.read && Some(brief.id) != self.read_here
        })
    }

    pub fn mark_shown(&mut self) {
        let Some(id) = self.snapshot.today.as_ref().map(|brief| brief.id) else {
            return;
        };
        if !self.unread() {
            return;
        }
        self.read_here = Some(id);
        if let Some(paths) = &self.paths {
            self.marks.request((paths.clone(), id), |(paths, id)| {
                if let Err(error) = brief::mark_read(&paths, id) {
                    eprintln!("sigil panel: cannot mark brief as read: {error}");
                }
            });
        }
    }
}

pub fn body(state: &TabsState) -> El {
    let title = col().child(label("Morning brief"));
    let Some(brief) = &state.brief.snapshot.today else {
        return match &state.brief.snapshot.last {
            Some(date) => title.child(empty_line(&format!("Last brief {date}."))),
            None => title.child(empty_line("No brief yet.")),
        };
    };
    let sections = col().children(
        ["Shipped", "Waiting", "Next"]
            .into_iter()
            .zip(&brief.sections)
            .filter(|(_, body)| !body.is_empty())
            .map(|(name, body)| {
                row()
                    .gap(12.0)
                    .py(7.0)
                    .child(
                        text(name)
                            .font(BODY_TYPE)
                            .w(70.0)
                            .color(if name == "Waiting" { ORANGE } else { INK_2 }.into()),
                    )
                    .child(
                        text(body.clone())
                            .font(BODY_TYPE)
                            .color(INK.into())
                            .wrap()
                            .grow(1.0),
                    )
            }),
    );
    title.child(
        col()
            .key("brief-sections")
            .max_h(BODY_MAX)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(sections),
    )
}
