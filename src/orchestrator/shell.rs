//! The shell a task's `command` is handed to.
//!
//! Every command is run as `<shell> -c <command>`, and the documented behaviour (variables
//! as `$NAME`, redirects, `./script.sh`) is POSIX `sh`'s. On Unix that is `sh`. Windows has
//! no `sh`, and neither of its own shells reads that syntax - `cmd` expands `%NAME%`,
//! PowerShell reads `$Env:NAME` - so there a POSIX shell is looked for instead, the one
//! Git for Windows ships, and the same job files run unchanged.

use tokio::process::Command;

/// A command that runs its first argument as shell source, once `-c` is added by the
/// caller. `configured` is `[orchestrator] shell`; empty means the platform's default.
pub fn command(configured: &str) -> anyhow::Result<Command> {

    if !configured.is_empty() {
        return Ok(Command::new(configured));
    }

    default_shell()
}

#[cfg(unix)]
fn default_shell() -> anyhow::Result<Command> {
    Ok(Command::new("sh"))
}

/// Whether a PATH directory holds a `bash.exe` that starts WSL rather than a POSIX shell
/// on this machine. Two of them do, and neither is caught by comparing paths the obvious
/// way.
///
/// `System32\\bash.exe` is the WSL launcher. Windows paths are case-insensitive, but
/// `Path::starts_with` compares components exactly, and the two spellings genuinely
/// differ in practice: `SystemRoot` reads `C:\\WINDOWS` while PATH carries
/// `C:\\Windows\\system32`. An exact comparison therefore lets the launcher through the
/// filter written to exclude it, and because System32 sits near the front of PATH it is
/// picked ahead of a real shell further down. A lowercased prefix test is what the
/// filesystem's own semantics mean here.
///
/// `WindowsApps\\bash.exe` is the App Execution Alias for the same launcher. It lives
/// under the user's LOCALAPPDATA, not under SystemRoot, so no comparison against the
/// system root can catch it however it is spelled; it has to be named.
#[cfg(windows)]
fn launches_wsl(dir: &std::path::Path, system_root: Option<&std::path::Path>) -> bool {

    let lowercase = |path: &std::path::Path| path.as_os_str().to_string_lossy().to_lowercase();

    let dir_lowercase = lowercase(dir);

    if let Some(root) = system_root {
        if dir_lowercase.starts_with(&lowercase(root)) {
            return true;
        }
    }

    dir_lowercase.ends_with("\\windowsapps") || dir_lowercase.ends_with("/windowsapps")
}

#[cfg(windows)]
fn default_shell() -> anyhow::Result<Command> {
    use std::path::PathBuf;

    // `System32\bash.exe` is the launcher for WSL, which runs a command in a Linux
    // machine that cannot see the Windows paths flowlite hands it. It is never the answer.
    let system_root = std::env::var_os("SystemRoot").map(PathBuf::from);

    let on_path = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .filter(|dir| !launches_wsl(dir, system_root.as_deref()))
        .flat_map(|dir| [dir.join("sh.exe"), dir.join("bash.exe")]);

    let git_for_windows = ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .chain(std::env::var_os("LOCALAPPDATA").map(|local| PathBuf::from(local).join("Programs")))
        .flat_map(|root| [
            root.join("Git").join("usr").join("bin").join("sh.exe"),
            root.join("Git").join("bin").join("bash.exe"),
        ]);

    on_path
        .chain(git_for_windows)
        .find(|candidate| candidate.is_file())
        .map(Command::new)
        .ok_or_else(|| anyhow::anyhow!(
            "no POSIX shell was found to run commands with. flowlite runs each command as \
             `sh -c`, which Windows does not have: install Git for Windows, or set \
             `shell` under [orchestrator] in flowlite.toml to the path of an sh or bash",
        ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_configured_shell_is_used_as_given() {
        let command = command("/opt/custom/sh").unwrap();

        assert_eq!(command.as_std().get_program(), "/opt/custom/sh");
    }

    #[test]
    fn with_none_configured_a_shell_is_found() {
        // Git for Windows is on every Windows machine this is developed and tested on.
        assert!(command("").is_ok());
    }
}
