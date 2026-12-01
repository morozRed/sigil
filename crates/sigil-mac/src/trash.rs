//! The macOS Trash, through `NSFileManager`, so a removed file can be put back.

use std::io;
use std::path::{Path, PathBuf};

/// Moves `path` to the Trash and returns where it landed, which differs from its name when the
/// Trash already held one like it.
#[cfg(target_os = "macos")]
pub fn trash_item(path: &Path) -> io::Result<PathBuf> {
    use objc2_foundation::{NSFileManager, NSString, NSURL};

    // `fileURLWithPath` resolves a relative or missing path without complaint.
    std::fs::symlink_metadata(path)?;
    let text = path.to_str().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "the path is not valid UTF-8")
    })?;
    let url = NSURL::fileURLWithPath(&NSString::from_str(text));
    let mut landed = None;
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, Some(&mut landed))
        .map_err(|error| io::Error::other(error.localizedDescription().to_string()))?;
    landed
        .and_then(|url| url.path())
        .map(|path| PathBuf::from(path.to_string()))
        .ok_or_else(|| io::Error::other("macOS did not say where the trashed file landed"))
}

#[cfg(not(target_os = "macos"))]
pub fn trash_item(_path: &Path) -> io::Result<PathBuf> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "trash is only supported on macOS",
    ))
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn a_trashed_file_leaves_its_folder_and_says_where_it_landed() {
        let dir = tempfile::tempdir().expect("tempdir");
        let original = dir
            .path()
            .join(format!("sigil-trash-test-{}.md", std::process::id()));
        std::fs::write(&original, "trash me").expect("write");
        let trashed = trash_item(&original).expect("trash");
        let gone = !original.exists();
        let words = std::fs::read_to_string(&trashed);
        // Undo renames the file back out of the Trash, which also empties what the test put
        // there. Done before the asserts, so a failure leaves nothing in the real Trash.
        let back = std::fs::rename(&trashed, &original);
        if back.is_err() {
            std::fs::remove_file(&trashed).expect("clean up the Trash");
        }
        assert!(gone);
        assert_eq!(words.expect("read the trashed file"), "trash me");
        back.expect("rename out of the Trash");
        assert!(original.exists() && !trashed.exists());

        std::fs::remove_file(&original).expect("remove");
        let missing = trash_item(&original).expect_err("already gone");
        assert_eq!(missing.kind(), io::ErrorKind::NotFound);
    }
}
