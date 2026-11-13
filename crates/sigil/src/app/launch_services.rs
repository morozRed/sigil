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

pub fn send_url(bundle_id: Option<&str>, url: &str) {
    match command().args(open_args(bundle_id, url)).spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || child.wait());
        }
        Err(error) => eprintln!("sigil: could not open URL: {error}"),
    }
}

pub fn open_file(path: &Path) -> std::io::Result<ExitStatus> {
    command().arg(path).status()
}

fn command() -> Command {
    let mut command = Command::new("/usr/bin/open");
    command.stdin(Stdio::null()).stdout(Stdio::null());
    command
}
