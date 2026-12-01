//! The briefing as plain text.

use std::fmt::Write as _;

use super::Brief;

impl Brief {
    /// What `sigil summary` prints.
    pub fn to_text(&self) -> String {
        if self.is_empty() {
            return "Nothing open.\n".to_owned();
        }
        let mut text = String::new();
        if !self.headline.is_empty() {
            let _ = writeln!(text, "{}", self.headline);
        }
        if !self.waiting.is_empty() {
            if !text.is_empty() {
                text.push('\n');
            }
            let _ = writeln!(text, "Waiting");
            for name in &self.waiting {
                let _ = writeln!(text, "  {name} is waiting on you.");
            }
        }
        if !self.streams.is_empty() {
            if !text.is_empty() {
                text.push('\n');
            }
            for stream in &self.streams {
                if stream.meta.is_empty() {
                    let _ = writeln!(text, "{}", stream.name);
                } else {
                    let _ = writeln!(text, "{} · {}", stream.name, stream.meta);
                }
                if !stream.gist.is_empty() {
                    let _ = writeln!(text, "  {}", stream.gist);
                }
                for thread in &stream.threads {
                    if thread.meta.is_empty() {
                        let _ = writeln!(text, "  - {}", thread.title);
                    } else {
                        let _ = writeln!(text, "  - {} ({})", thread.title, thread.meta);
                    }
                    if !thread.detail.is_empty() {
                        let _ = writeln!(text, "    {}", thread.detail);
                    }
                }
            }
        }
        if !self.parked.is_empty() {
            if !text.is_empty() {
                text.push('\n');
            }
            let names: Vec<&str> = self.parked.iter().map(|s| s.name.as_str()).collect();
            let _ = writeln!(text, "Parked: {}", names.join(" · "));
        }
        if !self.landed.is_empty() {
            if !text.is_empty() {
                text.push('\n');
            }
            let titles: Vec<String> = self
                .landed
                .iter()
                .map(|item| format!("{} · {}", item.title, item.when))
                .collect();
            let _ = writeln!(text, "Landed: {}", titles.join(" · "));
        }
        if !self.resting.is_empty() {
            if !text.is_empty() && self.landed.is_empty() {
                text.push('\n');
            }
            let titles: Vec<&str> = self.resting.iter().map(|t| t.title.as_str()).collect();
            let _ = writeln!(text, "Resting: {}", titles.join(" · "));
        }
        text
    }
}
