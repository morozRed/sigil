//! What only makes sense inside the bundled app: its identity, its links and its notifications.

pub mod brief;
pub mod launch_services;
pub mod notify;
#[cfg(test)]
mod notify_tests;
pub mod url;
#[cfg(test)]
mod url_tests;

use std::path::{Path, PathBuf};

pub const BUNDLE_ID: &str = "io.github.morozred.sigil-notes";
pub const SCHEME: &str = "sigil";
pub const EXECUTABLE: &str = "sigil";

/// A `.app` and the id its `Info.plist` declares. A lane bundle has its own id, so every
/// command that targets "the app" names it by this id and never by the scheme alone.
#[derive(Debug, PartialEq)]
pub struct Bundle {
    pub path: PathBuf,
    pub id: String,
}

impl Bundle {
    /// The path is made absolute here, because the login job it writes runs with another
    /// working directory.
    pub fn read(path: &Path) -> Result<Bundle, String> {
        let path =
            std::fs::canonicalize(path).map_err(|error| format!("{}: {error}", path.display()))?;
        let plist = path.join("Contents/Info.plist");
        let info = plist::Value::from_file(&plist)
            .map_err(|error| format!("{}: {error}", plist.display()))?;
        let id = info
            .as_dictionary()
            .and_then(|info| info.get("CFBundleIdentifier"))
            .and_then(plist::Value::as_string)
            .ok_or_else(|| format!("{} has no CFBundleIdentifier", plist.display()))?;
        Ok(Bundle {
            id: id.to_owned(),
            path,
        })
    }

    /// The bundle this process runs from.
    pub fn current() -> Result<Bundle, String> {
        let exe = std::env::current_exe()
            .and_then(std::fs::canonicalize)
            .map_err(|error| format!("cannot find this executable: {error}"))?;
        let app = containing(&exe).ok_or_else(|| {
            format!(
                "{} is not inside an app bundle; run it from Sigil Notes.app/Contents/MacOS/{EXECUTABLE} (scripts/bundle.sh builds one)",
                exe.display()
            )
        })?;
        Bundle::read(app)
    }

    pub fn executable(&self) -> PathBuf {
        self.path.join("Contents/MacOS").join(EXECUTABLE)
    }
}

/// The `.app` an executable at `<app>/Contents/MacOS/<name>` belongs to.
pub fn containing(exe: &Path) -> Option<&Path> {
    let app = exe.parent()?.parent()?.parent()?;
    let inside = exe.parent()?.ends_with("Contents/MacOS");
    (inside && app.extension().is_some_and(|extension| extension == "app")).then_some(app)
}

/// Opens the note's file in the default Markdown editor. The walk for the id can touch the disk,
/// so it runs off the UI thread.
pub fn open_note(id: sigil_core::NoteId) {
    std::thread::spawn(move || {
        let found = sigil_core::Paths::resolve()
            .and_then(|paths| sigil_core::Store::new(paths).find(id))
            .and_then(|path| {
                std::path::absolute(&path).map_err(|source| sigil_core::Error::Io { path, source })
            });
        match found {
            Ok(path) => match launch_services::open_file(&path) {
                Ok(status) if status.success() => {}
                Ok(status) => eprintln!("sigil: cannot open {}: {status}", path.display()),
                Err(error) => eprintln!("sigil: cannot open {}: {error}", path.display()),
            },
            Err(error) => eprintln!("sigil panel: cannot open note {id}: {error}"),
        }
    });
}
