use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

use serde_json::Value;

/// The path of a built `fake_agent`, for tests in other crates. Cargo sets
/// `CARGO_BIN_EXE_fake_agent` only for sigil-acp's own tests, so the first call runs
/// `cargo build -p sigil-acp --bin fake_agent` and later calls reuse its path.
///
/// SG-15 and SG-16 tests depend on this crate with the feature on:
///
/// ```toml
/// [dev-dependencies]
/// sigil-acp = { path = "../sigil-acp", features = ["test-support"] }
/// ```
///
/// then point a profile at it, with `--hang` for an agent that takes the prompt and never
/// answers or exits until it is killed:
///
/// ```ignore
/// let launch = sigil_acp::Launch {
///     agent: "fake".parse().unwrap(),
///     command: sigil_acp::fake_agent_path().to_owned(),
///     args: vec!["--hang".into()],
///     env: Default::default(),
///     policy: sigil_core::config::PermissionPolicy::NotesOnly,
/// };
/// ```
///
/// A test that goes through `config.yaml` writes `command: <that path>` in an `agents` entry.
/// The build is a debug build in the workspace's target folder, or `CARGO_TARGET_DIR`.
///
/// # Panics
///
/// When cargo cannot build `fake_agent`.
pub fn fake_agent_path() -> &'static Path {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(build)
}

fn build() -> PathBuf {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let output = Command::new(cargo)
        .args([
            "build",
            "--quiet",
            "--message-format=json",
            "--bin",
            "fake_agent",
        ])
        .arg("--manifest-path")
        .arg(&manifest)
        .stderr(Stdio::inherit())
        .output()
        .expect("cargo runs");
    assert!(
        output.status.success(),
        "cargo build --bin fake_agent failed"
    );
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|message| message["target"]["name"] == "fake_agent")
        .find_map(|message| message["executable"].as_str().map(PathBuf::from))
        .expect("cargo reports the fake_agent executable")
}
