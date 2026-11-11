use std::path::{Path, PathBuf};

use sigil_core::config::PermissionPolicy;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    Deny(String),
}

/// Answers an agent's file reads and permission requests. It only answers what the agent asks
/// over ACP, so it is not a sandbox: an agent that reads through its own tools never asks.
#[derive(Clone, Debug)]
pub struct Policy {
    rule: PermissionPolicy,
    roots: Vec<PathBuf>,
}

impl Policy {
    /// The roots are resolved once here, so a read is judged by where its path really lands
    /// after symlinks and `..`, never by how it is spelled.
    pub fn new(rule: PermissionPolicy, notes: &Path, cwd: &Path) -> Policy {
        let roots = match rule {
            PermissionPolicy::NotesAndCwd => vec![notes, cwd],
            PermissionPolicy::NotesOnly => vec![notes],
        };
        Policy {
            rule,
            roots: roots
                .into_iter()
                .filter_map(|root| root.canonicalize().ok())
                .collect(),
        }
    }

    pub fn read(&self, path: &Path) -> Verdict {
        if !path.is_absolute() {
            return Verdict::Deny("the path is not absolute".into());
        }
        match path.canonicalize() {
            Ok(real) if self.roots.iter().any(|root| real.starts_with(root)) => Verdict::Allow,
            Ok(_) => Verdict::Deny(match self.rule {
                PermissionPolicy::NotesAndCwd => "it is outside notes/ and the session cwd".into(),
                PermissionPolicy::NotesOnly => "it is outside notes/".into(),
            }),
            Err(e) => Verdict::Deny(format!("it cannot be resolved: {e}")),
        }
    }

    /// Every v1 run is read-only. The `tools` list in `session/new` is the first fence, and
    /// this refusal is the second.
    pub fn permission(&self) -> Verdict {
        Verdict::Deny("Sigil runs agents read-only and refuses every permission request".into())
    }
}

#[cfg(test)]
#[path = "policy_tests.rs"]
mod tests;
