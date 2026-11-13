use super::{Line, Tone};

pub enum AgentState<'a> {
    Waiting,
    Running(&'a str),
    Done,
}

pub fn agents<'a>(agents: impl IntoIterator<Item = (&'a str, AgentState<'a>)>) -> Vec<Line> {
    use Tone::{Highlight, Plain, Waiting};
    let mut lines: Vec<_> = agents
        .into_iter()
        .filter_map(|(tool, state)| match state {
            AgentState::Waiting => Some(Line::new([
                (tool, Highlight),
                (" needs one answer from you.", Waiting),
            ])),
            AgentState::Running(project) => Some(Line::new([
                (tool, Highlight),
                (" is running in ", Plain),
                (project, Highlight),
                (".", Plain),
            ])),
            AgentState::Done => None,
        })
        .take(3)
        .collect();
    if lines.is_empty() {
        lines.push(Line::plain("No agents running."));
    }
    lines
}

pub fn hooks<'a>(
    hooks: impl IntoIterator<Item = (&'a str, &'a str, Option<&'a str>)>,
) -> Vec<Line> {
    use Tone::{Highlight, Plain};
    let mut lines: Vec<_> = hooks
        .into_iter()
        .take(3)
        .map(|(name, time, day)| {
            Line::new([
                (name, Highlight),
                (" at ", Plain),
                (
                    time.strip_prefix('0')
                        .filter(|tail| !tail.starts_with(':'))
                        .unwrap_or(time),
                    Plain,
                ),
                (if day.is_some() { " " } else { "" }, Plain),
                (day.unwrap_or_default(), Plain),
                (".", Plain),
            ])
        })
        .collect();
    if lines.is_empty() {
        lines.push(Line::plain("No hooks scheduled."));
    }
    lines
}

#[cfg(test)]
#[path = "templates_tests.rs"]
mod tests;
