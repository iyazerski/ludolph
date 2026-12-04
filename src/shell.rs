//! launchd, and on Linux whatever ran `piron connect`, gives a bare environment; import the
//! login shell's tool paths, API keys and proxy settings.

use std::ffi::CStr;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

const TIMEOUT: Duration = Duration::from_secs(10);
const MARK: &str = "_PIRON_ENV_";
const SKIP: [&str; 4] = ["PWD", "OLDPWD", "SHLVL", "_"];

/// Add the login shell's environment to the engine's from now on, or keep
/// the inherited one alone if it can't be read. Also ensures standard user bin
/// folders (~/.local/bin, $XDG_BIN_HOME) are on PATH so tools installed by
/// Piron (such as browse and cua-driver) work without restarting.
///
/// # Safety
///
/// No other thread may be running, since it changes the environment.
pub unsafe fn adopt_login_env() {
    match login_env() {
        Ok(vars) => {
            for (name, value) in vars {
                // SAFETY: the caller promises there's only this thread.
                unsafe { std::env::set_var(name, value) };
            }
        }
        Err(e) => eprintln!("keeping the inherited environment: {e:#}"),
    }
    if let Some(path) = augmented_path(
        std::env::var_os("PATH").as_deref(),
        std::env::var_os("XDG_BIN_HOME").as_deref(),
        std::env::var_os("XDG_DATA_HOME").as_deref(),
        std::env::var_os("PI_CODING_AGENT_DIR").as_deref(),
        std::env::var_os("HOME").as_deref(),
    ) {
        // SAFETY: the caller promises there's only this thread.
        unsafe { std::env::set_var("PATH", path) };
    }
}

fn augmented_path(
    current: Option<&std::ffi::OsStr>,
    xdg_bin: Option<&std::ffi::OsStr>,
    xdg_data: Option<&std::ffi::OsStr>,
    pi_agent_dir: Option<&std::ffi::OsStr>,
    home: Option<&std::ffi::OsStr>,
) -> Option<std::ffi::OsString> {
    let mut dirs: Vec<PathBuf> = current
        .map(std::env::split_paths)
        .into_iter()
        .flatten()
        .collect();
    let mut extras = Vec::new();
    if let Some(dir) = xdg_bin.filter(|d| !d.is_empty()) {
        extras.push(PathBuf::from(dir));
    }
    if let Some(home) = home.filter(|h| !h.is_empty()) {
        extras.push(PathBuf::from(home).join(".local/bin"));
    }
    // Managed search tools (rg, fd) live in pi's bin dir; keep it on PATH for engine-run jobs too.
    if let Some(dir) = pi_agent_dir.filter(|d| !d.is_empty()) {
        extras.push(PathBuf::from(dir).join("bin"));
    } else if let Some(home) = home.filter(|h| !h.is_empty()) {
        extras.push(PathBuf::from(home).join(".pi/agent/bin"));
    }
    // Piron's pi installer puts a standalone Node.js here when none was installed; keep it as a
    // fallback so `pi install` / `pi update` can run npm without a shell profile edit.
    if let Some(dir) = xdg_data.filter(|d| !d.is_empty()) {
        extras.push(PathBuf::from(dir).join("pi-node/current/bin"));
    } else if let Some(home) = home.filter(|h| !h.is_empty()) {
        extras.push(PathBuf::from(home).join(".local/share/pi-node/current/bin"));
    }
    let mut changed = false;
    for extra in extras {
        if !dirs.iter().any(|d| d == &extra) {
            dirs.push(extra);
            changed = true;
        }
    }
    changed.then(|| std::env::join_paths(dirs).ok()).flatten()
}

fn login_env() -> Result<Vec<(String, String)>> {
    let shell = user_shell().unwrap_or_else(|| "/bin/zsh".into());
    // Interactive and login, so both `.zprofile` and `.zshrc` edits count.
    // `env` prints the same in every shell, fish's list `PATH` included.
    let mut child = Command::new(&shell)
        .args([
            "-i",
            "-l",
            "-c",
            &format!("printf '{MARK}'; /usr/bin/env -0; printf '{MARK}'"),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("running {}", shell.display()))?;
    let mut stdout = child.stdout.take().context("the shell has no stdout")?;
    // Read alongside waiting, so chatty rc files can't fill the pipe.
    let reader = std::thread::spawn(move || {
        let mut out = String::new();
        stdout.read_to_string(&mut out).map(|_| out)
    });
    let deadline = Instant::now() + TIMEOUT;
    while child.try_wait()?.is_none() {
        if Instant::now() > deadline {
            drop(child.kill());
            drop(child.wait());
            bail!(
                "{} didn't answer in {}s",
                shell.display(),
                TIMEOUT.as_secs()
            );
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let out = reader.join().expect("the reader doesn't panic")?;
    let block = out.split(MARK).nth(1).unwrap_or_default();
    let vars: Vec<(String, String)> = block
        .split('\0')
        .filter_map(|var| var.split_once('='))
        .filter(|(name, _)| !name.is_empty() && !SKIP.contains(name))
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect();
    if !vars.iter().any(|(name, _)| name == "PATH") {
        bail!("{} printed no environment", shell.display());
    }
    Ok(vars)
}

/// Your login shell, from the user database rather than `SHELL`, which
/// launchd may not set.
fn user_shell() -> Option<PathBuf> {
    // SAFETY: `getpwuid` returns null or a record that stays valid until the
    // next call, and no other thread calls it.
    let record = unsafe { libc::getpwuid(libc::getuid()).as_ref() }?;
    if record.pw_shell.is_null() {
        return None;
    }
    // SAFETY: `pw_shell` is a NUL-terminated string in that record.
    let shell = unsafe { CStr::from_ptr(record.pw_shell) };
    Some(PathBuf::from(shell.to_str().ok()?))
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::path::PathBuf;

    use super::augmented_path;

    #[test]
    fn augmented_path_appends_missing_user_bins_without_duplicating() {
        let out = augmented_path(
            Some(OsStr::new("/usr/bin:/bin")),
            None,
            None,
            None,
            Some(OsStr::new("/Users/alice")),
        )
        .expect("appended user bin folders");
        let parts: Vec<PathBuf> = std::env::split_paths(&out).collect();
        assert_eq!(
            parts,
            vec![
                PathBuf::from("/usr/bin"),
                PathBuf::from("/bin"),
                PathBuf::from("/Users/alice/.local/bin"),
                PathBuf::from("/Users/alice/.pi/agent/bin"),
                PathBuf::from("/Users/alice/.local/share/pi-node/current/bin"),
            ]
        );
        assert!(
            augmented_path(
                Some(&out),
                None,
                None,
                None,
                Some(OsStr::new("/Users/alice"))
            )
            .is_none()
        );
    }
}
