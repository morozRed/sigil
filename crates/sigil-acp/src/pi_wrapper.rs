//! Read-only wrapper for `pi-acp`: pins `PI_ACP_PI_COMMAND` to a tiny POSIX shell shim that
//! restricts `pi` to read-only built-in tools and disables extensions, MCP, skills, context files,
//! and persisted session logs.

use std::fs::Permissions;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use sigil_core::Paths;
use sigil_core::writer::{Mode, create_dir_durable, write_atomic};

use crate::Error;
use crate::profile::{Launch, resolve_binary};

const PI_READONLY_FLAGS: &str = "--tools read,grep,find,ls --no-extensions --no-mcp --no-skills --no-context-files --no-session";

fn is_pi_acp(launch: &Launch) -> bool {
    launch.command.to_string_lossy().contains("pi-acp")
        || launch.args.iter().any(|arg| arg.contains("pi-acp"))
}

/// Ensures `pi-acp` launches `pi` through Sigil's read-only wrapper script unless the caller's
/// profile already pins `PI_ACP_PI_COMMAND`.
pub(crate) fn maybe_inject(
    paths: &Paths,
    launch: &Launch,
    command: &mut std::process::Command,
) -> Result<(), Error> {
    if !is_pi_acp(launch) || launch.env.contains_key("PI_ACP_PI_COMMAND") {
        return Ok(());
    }
    let pi_bin =
        resolve_binary("pi", launch.env.get("PATH").map(String::as_str)).ok_or_else(|| {
            Error::Command {
                agent: launch.agent.clone(),
                command: PathBuf::from("pi"),
                reason: "it is not on PATH or your login shell's PATH".into(),
            }
        })?;
    let wrapper = write_wrapper(paths, &pi_bin)?;
    command.env("PI_ACP_PI_COMMAND", wrapper);
    Ok(())
}

fn write_wrapper(paths: &Paths, pi_bin: &Path) -> Result<PathBuf, Error> {
    let dir = paths.state.join("acp");
    create_dir_durable(&dir).map_err(Error::Store)?;
    let script = dir.join("pi-readonly.sh");
    let raw = pi_bin.to_str().ok_or_else(|| Error::Agent {
        agent: "pi".parse().expect("pi is a valid agent id"),
        reason: "pi binary path is not UTF-8".into(),
    })?;
    let escaped = raw.replace('\'', "'\\''");
    let content = format!("#!/bin/sh\nexec '{escaped}' {PI_READONLY_FLAGS} \"$@\"\n");
    write_atomic(&script, content.as_bytes(), Mode::Replace).map_err(Error::Store)?;
    std::fs::set_permissions(&script, Permissions::from_mode(0o700)).map_err(|source| {
        Error::Store(sigil_core::Error::Io {
            path: script.clone(),
            source,
        })
    })?;
    Ok(script)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use sigil_core::Config;
    use sigil_core::config::PermissionPolicy;

    use super::*;

    fn test_paths() -> (tempfile::TempDir, Paths) {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path().to_path_buf(), &Config::default());
        paths.ensure().unwrap();
        (dir, paths)
    }

    #[test]
    fn wrapper_escapes_single_quotes_sets_executable_bit_and_passes_readonly_flags() {
        let (dir, paths) = test_paths();
        let weird_dir = dir.path().join("bin's");
        std::fs::create_dir(&weird_dir).unwrap();
        let pi_bin = weird_dir.join("pi");
        std::fs::write(&pi_bin, "#!/bin/sh\nprintf '%s\\n' \"$*\"\n").unwrap();
        std::fs::set_permissions(&pi_bin, Permissions::from_mode(0o755)).unwrap();

        let wrapper = write_wrapper(&paths, &pi_bin).unwrap();
        let mode = std::fs::metadata(&wrapper).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);
        let text = std::fs::read_to_string(&wrapper).unwrap();
        assert!(text.contains(r"'/"), "{text}");
        assert!(text.contains(r"bin'\''s/pi"), "{text}");
        assert!(text.contains(PI_READONLY_FLAGS), "{text}");

        let output = std::process::Command::new(&wrapper)
            .args(["--mode", "rpc"])
            .output()
            .unwrap();
        assert!(output.status.success());
        let printed = String::from_utf8_lossy(&output.stdout);
        assert!(printed.contains("--tools read,grep,find,ls"));
        assert!(printed.contains("--no-extensions --no-mcp"));
        assert!(printed.contains("--mode rpc"));
    }

    #[test]
    fn maybe_inject_respects_custom_pi_command_and_skips_non_pi_acp() {
        let (dir, paths) = test_paths();
        let bin_dir = dir.path().join("bin");
        std::fs::create_dir(&bin_dir).unwrap();
        let pi_bin = bin_dir.join("pi");
        std::fs::write(&pi_bin, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&pi_bin, Permissions::from_mode(0o755)).unwrap();

        let launch = Launch {
            agent: "pi".parse().unwrap(),
            command: "npx".into(),
            args: vec!["--yes".into(), "pi-acp@0.0.35".into()],
            env: BTreeMap::from([("PATH".into(), bin_dir.display().to_string())]),
            policy: PermissionPolicy::NotesAndCwd,
        };
        let mut cmd = std::process::Command::new("npx");
        maybe_inject(&paths, &launch, &mut cmd).unwrap();
        assert!(paths.state.join("acp/pi-readonly.sh").is_file());

        // Custom PI_ACP_PI_COMMAND overrides injection.
        let (_, paths2) = test_paths();
        let mut overridden = launch.clone();
        overridden
            .env
            .insert("PI_ACP_PI_COMMAND".into(), "/custom/pi".into());
        let mut cmd2 = std::process::Command::new("npx");
        maybe_inject(&paths2, &overridden, &mut cmd2).unwrap();
        assert!(!paths2.state.join("acp/pi-readonly.sh").exists());
    }
}
