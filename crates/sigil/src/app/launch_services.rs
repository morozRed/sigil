use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};

/// `open` arguments that hand `url` to this bundle alone. Without `-b`, Launch Services picks the
/// scheme's default app, which can be another copy of Sigil.
pub fn open_args(bundle_id: Option<&str>, url: &str) -> Vec<String> {
    let mut args = vec!["-g".to_owned()];
    if let Some(id) = bundle_id {
        args.extend(["-b".to_owned(), id.to_owned()]);
    }
    args.push(url.to_owned());
    args
}

pub fn send_url_sync(bundle_id: Option<&str>, url: &str) -> std::io::Result<ExitStatus> {
    command().args(open_args(bundle_id, url)).status()
}

pub fn open_file(path: &Path) -> std::io::Result<ExitStatus> {
    command().arg(path).status()
}

/// `--` ends the options, so the address is never read as one.
pub fn open_url(url: &str) -> std::io::Result<ExitStatus> {
    command().args(["--", url]).status()
}

fn command() -> Command {
    let mut command = Command::new("/usr/bin/open");
    command.stdin(Stdio::null()).stdout(Stdio::null());
    command
}
