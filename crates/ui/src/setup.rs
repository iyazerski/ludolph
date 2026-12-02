use anyhow::Result;

#[cfg(unix)]
use std::time::Duration;

#[cfg(unix)]
use anyhow::{Context, bail};
#[cfg(unix)]
use std::ffi::CStr;
#[cfg(unix)]
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::process::Stdio;
#[cfg(unix)]
use tokio::io::AsyncWriteExt;
#[cfg(unix)]
use tokio::process::Command;

#[cfg(unix)]
const SHELL_TIMEOUT: Duration = Duration::from_secs(10);
#[cfg(unix)]
const VERSION_TIMEOUT: Duration = Duration::from_secs(10);
#[cfg(unix)]
const INSTALL_TIMEOUT: Duration = Duration::from_secs(10 * 60);
#[cfg(unix)]
const MARK: &str = "_PIRON_PATH_";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PiInfo {
    pub version: String,
    pub location: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallError {
    pub message: String,
    pub log: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Checking,
    #[cfg(windows)]
    NeedsWsl(String),
    #[cfg(windows)]
    NeedsEngine(String),
    /// On Windows, the WSL distribution name. On macOS and Linux, `None`.
    NeedsPi(Option<String>),
    #[cfg(windows)]
    InstallingEngine,
    InstallingPi,
    Ready,
    Failed {
        message: String,
        log: Option<String>,
    },
}

pub async fn inspect() -> Result<Status> {
    #[cfg(windows)]
    {
        crate::wsl::inspect().await
    }
    #[cfg(unix)]
    {
        match find_pi().await {
            Some(_) => Ok(Status::Ready),
            None => Ok(Status::NeedsPi(None)),
        }
    }
}

pub async fn inspect_pi() -> Result<Option<PiInfo>> {
    #[cfg(windows)]
    {
        crate::wsl::inspect_pi().await
    }
    #[cfg(unix)]
    {
        let Some(pi) = find_pi().await else {
            return Ok(None);
        };
        let version = read_pi_version(&pi).await?;
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let location = match home.and_then(|home| pi.strip_prefix(home).ok().map(Path::to_owned)) {
            Some(rest) => Path::new("~").join(rest),
            None => pi,
        };
        Ok(Some(PiInfo {
            version,
            location: location.display().to_string(),
        }))
    }
}

pub async fn install_pi(distribution: Option<&str>) -> std::result::Result<PiInfo, InstallError> {
    #[cfg(windows)]
    {
        crate::wsl::install_pi(distribution).await
    }
    #[cfg(unix)]
    {
        let _ = distribution;
        install_pi_unix().await
    }
}

/// Runs `pi update`, which knows how this pi was installed: by pi's installer, npm, Bun, or a
/// command the user set up.
pub async fn update_pi() -> std::result::Result<PiInfo, InstallError> {
    #[cfg(windows)]
    {
        crate::wsl::update_pi().await
    }
    #[cfg(unix)]
    {
        let pi = find_pi().await.ok_or_else(|| InstallError {
            message: "Piron couldn't find pi to update.".to_owned(),
            log: None,
        })?;
        let mut command = Command::new(pi);
        command.args(["update", "--self"]).stdin(Stdio::null());
        run_pi_setup(command, None, "pi update").await
    }
}

#[cfg(unix)]
async fn install_pi_unix() -> std::result::Result<PiInfo, InstallError> {
    let mut command = Command::new("/bin/sh");
    command.arg("-s").stdin(Stdio::piped());
    run_pi_setup(
        command,
        Some(include_bytes!("../../../scripts/pi-install.sh")),
        "pi's installer",
    )
    .await
}

/// Runs `what` to install or update pi, then checks the pi it left.
#[cfg(unix)]
async fn run_pi_setup(
    mut command: Command,
    script: Option<&[u8]>,
    what: &str,
) -> std::result::Result<PiInfo, InstallError> {
    command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(path) = login_path().await {
        command.env("PATH", path);
    }
    // SAFETY: `setsid` is async-signal-safe and detaches from any controlling terminal so
    // pi's installer runs non-interactively even when Piron is launched from a terminal.
    unsafe {
        command.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let mut child = command.spawn().map_err(|e| InstallError {
        message: format!("starting {what}: {e}"),
        log: None,
    })?;
    if let Some(script) = script {
        let mut stdin = child.stdin.take().ok_or_else(|| InstallError {
            message: format!("opening {what} input"),
            log: None,
        })?;
        if let Err(e) = stdin.write_all(script).await {
            return Err(InstallError {
                message: format!("sending {what} script: {e}"),
                log: None,
            });
        }
    }
    let output = tokio::time::timeout(INSTALL_TIMEOUT, child.wait_with_output())
        .await
        .map_err(|_| InstallError {
            message: format!(
                "{what} took over {} minutes",
                INSTALL_TIMEOUT.as_secs() / 60
            ),
            log: None,
        })?
        .map_err(|e| InstallError {
            message: format!("running {what}: {e}"),
            log: None,
        })?;
    if !output.status.success() {
        let both = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let log = plain(&both);
        let message = match output.status.code() {
            Some(code) => format!("{what} failed (exit code {code})"),
            None => format!("{what} was stopped by a signal"),
        };
        return Err(InstallError {
            message,
            log: (!log.trim().is_empty()).then_some(log),
        });
    }
    match inspect_pi().await {
        Ok(Some(info)) => Ok(info),
        Ok(None) => Err(InstallError {
            message: format!("{what} finished, but Piron couldn't find pi afterwards."),
            log: None,
        }),
        Err(e) => Err(InstallError {
            message: format!("{what} finished, but checking pi's version failed: {e:#}"),
            log: None,
        }),
    }
}

#[cfg(unix)]
async fn find_pi() -> Option<PathBuf> {
    if let Some(pi) = find_pi_fast() {
        return Some(pi);
    }
    let path = login_path().await?;
    find_pi_in_dirs(std::env::split_paths(&path))
}

#[cfg(unix)]
fn find_pi_fast() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let agent_dir = std::env::var_os("PI_CODING_AGENT_DIR")
        .map(PathBuf::from)
        .or_else(|| home.as_ref().map(|h| h.join(".pi/agent")));
    let path = std::env::var_os("PATH").unwrap_or_default();
    let managed = agent_dir.into_iter().map(|dir| dir.join("bin"));
    let home_dirs = home.into_iter().flat_map(|h| {
        [".pi/agent/bin", ".local/bin", ".bun/bin", ".npm-global/bin"].map(move |dir| h.join(dir))
    });
    let fixed = ["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from);
    find_pi_in_dirs(
        std::env::split_paths(&path)
            .chain(managed)
            .chain(home_dirs)
            .chain(fixed),
    )
}

#[cfg(unix)]
fn find_pi_in_dirs(dirs: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    dirs.into_iter()
        .map(|dir| dir.join("pi"))
        .find(|pi| pi.is_file())
}

#[cfg(unix)]
async fn read_pi_version(pi: &Path) -> Result<String> {
    if let Ok(version) = run_pi_version(pi, None).await {
        return Ok(version);
    }
    let path = login_path().await;
    run_pi_version(pi, path.as_deref()).await
}

#[cfg(unix)]
async fn run_pi_version(pi: &Path, path: Option<&str>) -> Result<String> {
    let mut command = Command::new(pi);
    command
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(path) = path {
        command.env("PATH", path);
    }
    let output = tokio::time::timeout(VERSION_TIMEOUT, command.output())
        .await
        .context("pi --version timed out")?
        .with_context(|| format!("running {}", pi.display()))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("pi --version failed: {}", stderr.trim());
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_version(&stdout).context("pi --version printed no version")
}

#[cfg(unix)]
async fn login_path() -> Option<String> {
    let shell = user_shell().unwrap_or_else(|| PathBuf::from("/bin/zsh"));
    let output = tokio::time::timeout(
        SHELL_TIMEOUT,
        Command::new(&shell)
            .args([
                "-i",
                "-l",
                "-c",
                &format!("printf '{MARK}'; /usr/bin/env -0; printf '{MARK}'"),
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .ok()?
    .ok()?;
    let out = String::from_utf8_lossy(&output.stdout);
    let block = out.split(MARK).nth(1)?;
    block
        .split('\0')
        .filter_map(|var| var.split_once('='))
        .find(|(name, _)| *name == "PATH")
        .map(|(_, value)| value.to_owned())
}

#[cfg(unix)]
fn user_shell() -> Option<PathBuf> {
    // SAFETY: `getuid` has no preconditions and can't fail.
    let uid = unsafe { libc::getuid() };
    let mut pwd = std::mem::MaybeUninit::<libc::passwd>::uninit();
    let mut buf = vec![0u8; 4096];
    let mut result = std::ptr::null_mut();
    // SAFETY: `pwd`, `buf`, and `result` are valid writable pointers with matching length.
    let rc = unsafe {
        libc::getpwuid_r(
            uid,
            pwd.as_mut_ptr(),
            buf.as_mut_ptr().cast(),
            buf.len(),
            &mut result,
        )
    };
    if rc != 0 || result.is_null() {
        return None;
    }
    // SAFETY: `getpwuid_r` succeeded and populated `pwd` with strings pointing into `buf`.
    let pwd = unsafe { pwd.assume_init() };
    if pwd.pw_shell.is_null() {
        return None;
    }
    // SAFETY: `pw_shell` is a NUL-terminated string inside `buf`.
    let shell = unsafe { CStr::from_ptr(pwd.pw_shell) };
    Some(PathBuf::from(shell.to_str().ok()?))
}

pub(crate) fn parse_version(stdout: &str) -> Option<String> {
    stdout
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_owned)
}

/// Terminal output as plain text: no color codes, and of the lines a progress bar redraws with
/// `\r`, only the last.
pub(crate) fn plain(output: &str) -> String {
    let mut text = String::with_capacity(output.len());
    let mut chars = output.chars();
    while let Some(c) = chars.next() {
        if c != '\x1b' {
            text.push(c);
        } else if chars.next() == Some('[') {
            for c in chars.by_ref() {
                if ('@'..='~').contains(&c) {
                    break;
                }
            }
        }
    }
    text.lines()
        .map(|line| {
            line.rsplit('\r')
                .find(|part| !part.is_empty())
                .unwrap_or("")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_strips_ansi_and_progress_redraws() {
        assert_eq!(
            plain("\x1b[32mok\x1b[0m\nstep 1\rstep 2\r\ndone"),
            "ok\nstep 2\ndone"
        );
    }

    #[test]
    fn parse_version_picks_first_non_empty_line() {
        assert_eq!(parse_version("\n  1.7.0 \n"), Some("1.7.0".to_owned()));
        assert_eq!(parse_version("   \n"), None);
    }

    #[cfg(unix)]
    #[test]
    fn find_pi_in_dirs_picks_first_existing_file() {
        let dir = std::env::temp_dir().join(format!("piron-setup-{}", uuid::Uuid::new_v4()));
        let first = dir.join("empty");
        let second = dir.join("bin");
        std::fs::create_dir_all(&first).unwrap();
        std::fs::create_dir_all(&second).unwrap();
        let pi = second.join("pi");
        std::fs::write(&pi, "#!/bin/sh\n").unwrap();

        assert_eq!(find_pi_in_dirs([first, second]), Some(pi));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
