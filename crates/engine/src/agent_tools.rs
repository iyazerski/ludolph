//! Piron's own pi extensions, the command-line tools its GUI extension drives, and the
//! pi-web-access package that backs Web access.
//!
//! Piron's own extensions ship inside Piron.app and load only into the chats the engine runs, so a
//! terminal pi doesn't load them. Web access uses pi's own package manager and settings so
//! terminal pi sees it too.

use std::fmt;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use semver::Version;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::process::Command;

use crate::settings::Settings;

/// Cua Driver's permission guide waits for the user to flip both switches.
const SETUP_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const BROWSE_STORE: &str =
    "https://chromewebstore.google.com/detail/mfnicocicmmlkpjnaffgihfjhdgjkdjg";
const WEB_ACCESS_PACKAGE: &str = "pi-web-access";
const WEB_ACCESS_SOURCE: &str = "npm:pi-web-access";
const WEB_ACCESS_REGISTRY: &str = "https://registry.npmjs.org/pi-web-access/latest";

pub fn pi_options(dir: &Path, settings: &Settings) -> (Vec<PathBuf>, Vec<(String, String)>) {
    // Keep background-jobs.js loaded so /piron-job-result still delivers in-flight continuations.
    let mut extensions = vec![dir.join("background-jobs.js"), dir.join("quota.js")];
    let mut env = Vec::new();
    if !settings.background_jobs {
        env.push(("PIRON_BACKGROUND_JOBS".to_owned(), "0".to_owned()));
    }
    if settings.tool_routing {
        extensions.push(dir.join("routing.js"));
    }
    if settings.second_opinion && !settings.second_opinion_reviewers.is_empty() {
        extensions.push(dir.join("second-opinion.js"));
        let reviewers = serde_json::to_string(&settings.second_opinion_reviewers)
            .expect("reviewers serialize to JSON");
        env.push(("PIRON_REVIEWERS".to_owned(), reviewers));
    }
    let gui: Vec<&str> = [
        (settings.browser_use, "browser"),
        (settings.computer_use, "computer"),
    ]
    .into_iter()
    .filter_map(|(on, role)| on.then_some(role))
    .collect();
    if !gui.is_empty() {
        extensions.push(dir.join("gui.js"));
        env.push(("PIRON_GUI_TOOLS".to_owned(), gui.join(",")));
        if let Some(model) = &settings.gui_model {
            env.push(("PIRON_GUI_MODEL".to_owned(), model.clone()));
        }
        if let Some(thinking) = &settings.gui_thinking {
            env.push(("PIRON_GUI_THINKING".to_owned(), thinking.clone()));
        }
    }
    (extensions, env)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolContext {
    pub pi: PathBuf,
    pub agent_dir: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AgentTool {
    Web,
    Browser,
    Computer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Missing,
    /// Installed in pi's packages, but its extension is disabled in pi's settings.
    Disabled,
    NeedsPermissions,
    /// browse is installed, but no browser has added its extension, so its tools can't run yet.
    Unpaired,
    Ready,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheck {
    pub installed: Option<String>,
    pub available: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum UpdateOutcome {
    Done {
        version: Option<String>,
        status: Status,
    },
    Failed {
        error: String,
        log: Option<String>,
    },
}

/// How a setup ended. A failure keeps the command's output for the user to copy, not to read inline.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Setup {
    Done(Status),
    /// The user adds browse's extension from `url` and enters `code` there, which stays good for
    /// 10 minutes.
    Pair {
        code: String,
        url: String,
    },
    Failed {
        error: String,
        log: Option<String>,
    },
}

#[derive(Debug)]
struct CommandFailed {
    status: ExitStatus,
    log: String,
}

impl fmt::Display for CommandFailed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.status.code() {
            Some(code) => write!(f, "it exited with code {code}"),
            None => write!(f, "it was stopped by a signal"),
        }
    }
}

impl std::error::Error for CommandFailed {}

#[derive(Deserialize)]
struct Permissions {
    accessibility: bool,
    screen_recording: bool,
}

#[derive(Deserialize)]
struct CuaUpdateCheck {
    current_version: String,
    latest_version: Option<String>,
    update_available: bool,
    error: Option<String>,
}

impl AgentTool {
    fn command(self) -> &'static str {
        match self {
            Self::Web => WEB_ACCESS_PACKAGE,
            Self::Browser => "browse",
            Self::Computer => "cua-driver",
        }
    }

    fn installer(self) -> &'static str {
        match self {
            Self::Web => "",
            // The extension runs browse in a subagent, so no agent's config gets it. Pairing with
            // the browser is a step of its own in `set_up`.
            Self::Browser => {
                "curl -fsSL https://opencode.ai/browse/install | bash -s -- --agent none --no-wait --no-open"
            }
            Self::Computer => "curl -fsSL https://cua.ai/driver/install.sh | bash",
        }
    }

    pub async fn status(self, ctx: &ToolContext) -> Result<Status> {
        if self == Self::Web {
            return Ok(web_status(&ctx.agent_dir));
        }
        // pi starts the tool's MCP server by name, so only a command on PATH counts.
        let Some(program) = on_path(self.command()) else {
            return Ok(Status::Missing);
        };
        match self {
            Self::Web => unreachable!(),
            Self::Browser => {
                let paired = run(Command::new(program).args(["pair", "--list"]))
                    .await
                    .context("browse couldn't list its paired browsers")?;
                Ok(if paired.starts_with("No paired browsers") {
                    Status::Unpaired
                } else {
                    Status::Ready
                })
            }
            Self::Computer => {
                let output = run(Command::new(program).args(["permissions", "status", "--json"]))
                    .await
                    .context("cua-driver couldn't check its permissions")?;
                let granted: Permissions =
                    serde_json::from_str(&output).context("reading cua-driver's permissions")?;
                Ok(if granted.accessibility && granted.screen_recording {
                    Status::Ready
                } else {
                    Status::NeedsPermissions
                })
            }
        }
    }

    pub async fn set_up(self, ctx: &ToolContext) -> Setup {
        match self.try_set_up(ctx).await {
            Ok(setup) => setup,
            Err(e) => match e.downcast_ref::<CommandFailed>() {
                // The log has the command's own words, so only the step that failed is shown.
                Some(failed) => Setup::Failed {
                    error: e.to_string(),
                    log: Some(failed.log.clone()),
                },
                None => Setup::Failed {
                    error: format!("{e:#}"),
                    log: None,
                },
            },
        }
    }

    async fn try_set_up(self, ctx: &ToolContext) -> Result<Setup> {
        if self == Self::Web {
            if self.status(ctx).await? == Status::Missing {
                run(pi_command(ctx).args(["install", WEB_ACCESS_SOURCE]))
                    .await
                    .context("pi install npm:pi-web-access failed")?;
            }
            let status = self.status(ctx).await?;
            if status == Status::Missing {
                bail!("pi-web-access finished installing, but it wasn't found in pi's settings.");
            }
            return Ok(Setup::Done(status));
        }
        let command = self.command();
        if self.status(ctx).await? == Status::Missing {
            run(Command::new("/bin/bash").args(["-c", self.installer()]))
                .await
                .with_context(|| format!("{command}'s installer failed"))?;
        }
        let status = match self.status(ctx).await? {
            Status::Missing => bail!(
                "{command} installed, but it isn't on PATH. Add its folder to PATH in your shell profile, then restart Piron."
            ),
            Status::Disabled => Status::Disabled,
            Status::NeedsPermissions => {
                let program = on_path(command).context("cua-driver disappeared")?;
                run(Command::new(program).args(["permissions", "grant"]))
                    .await
                    .context("cua-driver couldn't ask for Accessibility and Screen Recording")?;
                self.status(ctx).await?
            }
            // In WSL, the browser runs on Windows, where browse can't find or open it. Its
            // extension still reaches the relay inside WSL, which forwards localhost.
            Status::Unpaired if !cfg!(target_os = "macos") => {
                let program = on_path(command).context("browse disappeared")?;
                let output =
                    match run(Command::new(program).args(["pair", "--wait-seconds", "0"])).await {
                        Ok(stdout) => stdout,
                        // With no time to wait, it can't confirm the pairing, so it exits with 1.
                        Err(e) => e.downcast::<CommandFailed>()?.log,
                    };
                let code = output
                    .lines()
                    .find_map(|line| line.strip_prefix("Pairing code: "));
                return Ok(match code {
                    Some(code) => Setup::Pair {
                        code: code.trim().to_owned(),
                        url: BROWSE_STORE.to_owned(),
                    },
                    None => Setup::Failed {
                        error: "browse didn't print a pairing code".to_owned(),
                        log: Some(output),
                    },
                });
            }
            Status::Unpaired => {
                let program = on_path(command).context("browse disappeared")?;
                // Opens the Chrome Web Store, or the extension's setup page with a one-time code
                // once it's added, and waits for the browser to connect. It fails when none does.
                let paired = run(Command::new(program).args([
                    "install",
                    "--agent",
                    "none",
                    "--no-modify-path",
                    "--wait-seconds",
                    "180",
                ]))
                .await;
                let status = self.status(ctx).await?;
                if status == Status::Unpaired {
                    paired.context(
                        "no browser connected in time. Add the browse extension in your browser, then try again",
                    )?;
                }
                status
            }
            Status::Ready => Status::Ready,
        };
        Ok(Setup::Done(status))
    }

    pub async fn installed_version(self, ctx: &ToolContext) -> Option<String> {
        if self == Self::Web {
            return web_installed_version(&ctx.agent_dir);
        }
        let program = on_path(self.command())?;
        let output = run(Command::new(program).arg("--version")).await.ok()?;
        parse_version(self.command(), &output)
    }

    pub async fn check_update(self, ctx: &ToolContext, force: bool) -> UpdateCheck {
        if self == Self::Web {
            return check_web_update(&ctx.agent_dir).await;
        }
        let Some(program) = on_path(self.command()) else {
            return UpdateCheck {
                installed: None,
                available: None,
                error: None,
            };
        };
        let installed = run(Command::new(&program).arg("--version"))
            .await
            .ok()
            .and_then(|out| parse_version(self.command(), &out));
        match self {
            Self::Web => unreachable!(),
            Self::Browser => match run(Command::new(&program).args(["update", "--check"])).await {
                Ok(output) => {
                    let available = parse_browse_available(&output)
                        .filter(|next| installed.as_deref() != Some(next.as_str()));
                    UpdateCheck {
                        installed,
                        available,
                        error: None,
                    }
                }
                Err(e) => UpdateCheck {
                    installed,
                    available: None,
                    error: Some(format!("Couldn't check for updates: {e:#}")),
                },
            },
            Self::Computer => {
                let mut cmd = Command::new(&program);
                cmd.args(["check-update", "--json"]);
                if force {
                    cmd.arg("--no-cache");
                }
                match run(&mut cmd).await {
                    Ok(output) => match serde_json::from_str::<CuaUpdateCheck>(&output) {
                        Ok(check) => {
                            let current = normalize_version(&check.current_version)
                                .map(str::to_owned)
                                .or(installed);
                            let error = check
                                .error
                                .map(|e| e.trim().to_owned())
                                .filter(|e| !e.is_empty());
                            let available = check
                                .update_available
                                .then_some(check.latest_version)
                                .flatten()
                                .and_then(|v| normalize_version(&v).map(str::to_owned))
                                .filter(|next| current.as_deref() != Some(next.as_str()));
                            UpdateCheck {
                                installed: current,
                                available,
                                error,
                            }
                        }
                        Err(e) => UpdateCheck {
                            installed,
                            available: None,
                            error: Some(format!("Couldn't read update check: {e}")),
                        },
                    },
                    Err(e) => UpdateCheck {
                        installed,
                        available: None,
                        error: Some(format!("Couldn't check for updates: {e:#}")),
                    },
                }
            }
        }
    }

    pub async fn update(self, ctx: &ToolContext) -> UpdateOutcome {
        match self.try_update(ctx).await {
            Ok(outcome) => outcome,
            Err(e) => match e.downcast_ref::<CommandFailed>() {
                Some(failed) => UpdateOutcome::Failed {
                    error: e.to_string(),
                    log: Some(failed.log.clone()),
                },
                None => UpdateOutcome::Failed {
                    error: format!("{e:#}"),
                    log: None,
                },
            },
        }
    }

    async fn try_update(self, ctx: &ToolContext) -> Result<UpdateOutcome> {
        if self == Self::Web {
            let pkg = find_web_package(&ctx.agent_dir)
                .filter(|pkg| web_package_present(&ctx.agent_dir, pkg))
                .context("pi-web-access isn't installed")?;
            run(pi_command(ctx).args(["update", &pkg.source]))
                .await
                .context("pi-web-access update failed")?;
            let version = self.installed_version(ctx).await;
            let status = self.status(ctx).await?;
            return Ok(UpdateOutcome::Done { version, status });
        }
        let command = self.command();
        let program = on_path(command).with_context(|| format!("{command} isn't installed"))?;
        match self {
            Self::Web => unreachable!(),
            Self::Browser => {
                run(Command::new(&program).arg("update"))
                    .await
                    .context("browse update failed")?;
            }
            Self::Computer => {
                run(Command::new(&program).args(["update", "--apply"]))
                    .await
                    .context("cua-driver update failed")?;
            }
        }
        let version = self.installed_version(ctx).await;
        let status = self.status(ctx).await?;
        Ok(UpdateOutcome::Done { version, status })
    }
}

struct WebPackage {
    source: String,
    kind: WebPackageKind,
    enabled: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum WebPackageKind {
    Npm { pinned: bool },
    Git { rel_path: PathBuf },
}

fn pi_command(ctx: &ToolContext) -> Command {
    let mut cmd = Command::new(&ctx.pi);
    cmd.env("PI_CODING_AGENT_DIR", &ctx.agent_dir);
    cmd
}

fn web_status(agent_dir: &Path) -> Status {
    let Some(pkg) = find_web_package(agent_dir) else {
        return Status::Missing;
    };
    if !web_package_present(agent_dir, &pkg) {
        return Status::Missing;
    }
    if pkg.enabled {
        Status::Ready
    } else {
        Status::Disabled
    }
}

fn web_package_json(agent_dir: &Path, pkg: &WebPackage) -> PathBuf {
    match &pkg.kind {
        WebPackageKind::Npm { .. } => agent_dir
            .join("npm")
            .join("node_modules")
            .join(WEB_ACCESS_PACKAGE)
            .join("package.json"),
        WebPackageKind::Git { rel_path } => {
            agent_dir.join("git").join(rel_path).join("package.json")
        }
    }
}

fn web_package_present(agent_dir: &Path, pkg: &WebPackage) -> bool {
    web_package_json(agent_dir, pkg).is_file()
}

fn web_installed_version(agent_dir: &Path) -> Option<String> {
    let pkg = find_web_package(agent_dir)?;
    let content = std::fs::read_to_string(web_package_json(agent_dir, &pkg)).ok()?;
    let json: Value = serde_json::from_str(&content).ok()?;
    let version = json.get("version")?.as_str()?;
    normalize_version(version).map(str::to_owned)
}

async fn check_web_update(agent_dir: &Path) -> UpdateCheck {
    let Some(pkg) = find_web_package(agent_dir).filter(|p| web_package_present(agent_dir, p))
    else {
        return UpdateCheck {
            installed: None,
            available: None,
            error: None,
        };
    };
    let installed = web_installed_version(agent_dir);
    if !matches!(pkg.kind, WebPackageKind::Npm { pinned: false }) {
        return UpdateCheck {
            installed,
            available: None,
            error: None,
        };
    }
    #[derive(Deserialize)]
    struct RegistryLatest {
        version: String,
    }
    let output = run(Command::new("curl").args([
        "-fsSL",
        "-H",
        "Accept: application/json",
        "--max-time",
        "30",
        WEB_ACCESS_REGISTRY,
    ]))
    .await;
    match output {
        Ok(body) => match serde_json::from_str::<RegistryLatest>(&body) {
            Ok(latest) => {
                let available = normalize_version(&latest.version)
                    .filter(|next| {
                        installed
                            .as_deref()
                            .is_none_or(|cur| is_newer_semver(next, cur))
                    })
                    .map(str::to_owned);
                UpdateCheck {
                    installed,
                    available,
                    error: None,
                }
            }
            Err(e) => UpdateCheck {
                installed,
                available: None,
                error: Some(format!("Couldn't read update check: {e}")),
            },
        },
        Err(e) => UpdateCheck {
            installed,
            available: None,
            error: Some(format!("Couldn't check for updates: {e:#}")),
        },
    }
}

fn is_newer_semver(candidate: &str, current: &str) -> bool {
    match (Version::parse(candidate), Version::parse(current)) {
        (Ok(next), Ok(cur)) => next > cur,
        _ => candidate != current,
    }
}

fn find_web_package(agent_dir: &Path) -> Option<WebPackage> {
    let raw = std::fs::read_to_string(agent_dir.join("settings.json")).ok()?;
    let settings: Value = serde_json::from_str(&raw).ok()?;
    let packages = settings.get("packages")?.as_array()?;
    for entry in packages {
        let (source, extensions) = match entry {
            Value::String(source) => (source.as_str(), None),
            Value::Object(map) => (
                map.get("source").and_then(Value::as_str)?,
                map.get("extensions").and_then(Value::as_array),
            ),
            _ => continue,
        };
        let Some(kind) = parse_web_access_source(source) else {
            continue;
        };
        let enabled = extensions.is_none_or(|patterns| web_extension_enabled(patterns));
        return Some(WebPackage {
            source: source.to_owned(),
            kind,
            enabled,
        });
    }
    None
}

fn parse_web_access_source(source: &str) -> Option<WebPackageKind> {
    if let Some(spec) = source.strip_prefix("npm:") {
        let spec = spec.trim();
        if spec == WEB_ACCESS_PACKAGE {
            return Some(WebPackageKind::Npm { pinned: false });
        }
        if let Some(version) = spec.strip_prefix(&format!("{WEB_ACCESS_PACKAGE}@")) {
            let pinned = Version::parse(version.trim().trim_start_matches('v')).is_ok();
            return Some(WebPackageKind::Npm { pinned });
        }
        return None;
    }
    let without_scheme = source
        .strip_prefix("git:")
        .or_else(|| source.strip_prefix("https://"))
        .or_else(|| source.strip_prefix("http://"))
        .or_else(|| source.strip_prefix("ssh://"))
        .unwrap_or(source);
    // Strip a trailing `@ref` without touching `git@host:...`.
    let without_ref = match without_scheme.rsplit_once('@') {
        Some((head, tail)) if !tail.contains('/') && !tail.contains(':') => head,
        _ => without_scheme,
    };
    let without_user = without_ref
        .split_once('@')
        .map_or(without_ref, |(_, rest)| rest);
    let normalized = without_user
        .trim_end_matches('/')
        .strip_suffix(".git")
        .unwrap_or(without_user.trim_end_matches('/'))
        .replacen(':', "/", 1);
    let last = normalized.rsplit('/').next()?;
    (last == WEB_ACCESS_PACKAGE).then(|| WebPackageKind::Git {
        rel_path: PathBuf::from(normalized),
    })
}

fn web_extension_enabled(patterns: &[Value]) -> bool {
    if patterns.is_empty() {
        return false;
    }
    let strings: Vec<&str> = patterns.iter().filter_map(Value::as_str).collect();
    let plain: Vec<&str> = strings
        .iter()
        .copied()
        .filter(|p| !p.starts_with(['!', '+', '-']))
        .collect();
    let mut enabled = plain.is_empty() || plain.iter().any(|p| matches_dist_pattern(p));
    for pat in strings.iter().filter_map(|p| p.strip_prefix('!')) {
        if matches_dist_pattern(pat) {
            enabled = false;
        }
    }
    for pat in strings.iter().filter_map(|p| p.strip_prefix('+')) {
        if matches_dist_exact(pat) {
            enabled = true;
        }
    }
    for pat in strings.iter().filter_map(|p| p.strip_prefix('-')) {
        if matches_dist_exact(pat) {
            enabled = false;
        }
    }
    enabled
}

fn matches_dist_exact(pattern: &str) -> bool {
    let p = pattern.trim().trim_start_matches("./");
    matches!(p, "dist" | "dist/index.js")
}

fn matches_dist_pattern(pattern: &str) -> bool {
    let p = pattern.trim().trim_start_matches("./");
    matches_dist_exact(p) || matches!(p, "*" | "**" | "**/*.js" | "dist/*" | "dist/**")
}

fn normalize_version(raw: &str) -> Option<&str> {
    let v = raw.trim().trim_start_matches('v');
    (!v.is_empty()).then_some(v)
}

fn parse_version(command: &str, output: &str) -> Option<String> {
    let line = output.lines().find(|l| !l.trim().is_empty())?.trim();
    let rest = line.strip_prefix(command).map(str::trim).unwrap_or(line);
    let token = rest.split_whitespace().next()?;
    normalize_version(token).map(str::to_owned)
}

fn parse_browse_available(output: &str) -> Option<String> {
    output.lines().find_map(|line| {
        let rest = line.trim().strip_prefix("browse ")?;
        let version = rest
            .strip_suffix(" is available")
            .or_else(|| rest.split_once(" is available ").map(|(v, _)| v))?;
        normalize_version(version).map(str::to_owned)
    })
}

fn on_path(command: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(command))
        .find(|program| program.is_file())
}

async fn run(command: &mut Command) -> Result<String> {
    let child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let output = tokio::time::timeout(SETUP_TIMEOUT, child.wait_with_output())
        .await
        .with_context(|| format!("it took over {} minutes", SETUP_TIMEOUT.as_secs() / 60))??;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    if !output.status.success() {
        let both = format!("{stdout}{}", String::from_utf8_lossy(&output.stderr));
        return Err(CommandFailed {
            status: output.status,
            log: plain(&both),
        }
        .into());
    }
    Ok(stdout)
}

/// Terminal output as plain text: no color codes, and of the lines a progress bar redraws with
/// `\r`, only the last.
fn plain(output: &str) -> String {
    let mut text = String::with_capacity(output.len());
    let mut chars = output.chars();
    while let Some(c) = chars.next() {
        if c != '\x1b' {
            text.push(c);
        } else if chars.next() == Some('[') {
            // A CSI sequence ends at its first byte in @..=~.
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
    use std::path::PathBuf;

    use super::{
        Status, WebPackageKind, is_newer_semver, parse_browse_available, parse_version,
        parse_web_access_source, web_installed_version, web_status,
    };

    #[test]
    fn parses_tool_versions_and_browse_update_output() {
        assert_eq!(parse_version("browse", "0.3.0\n").as_deref(), Some("0.3.0"));
        assert_eq!(
            parse_version("cua-driver", "cua-driver 0.73.0\n").as_deref(),
            Some("0.73.0")
        );
        assert_eq!(
            parse_browse_available("browse 0.3.0 is up to date (stable channel).\n"),
            None
        );
        assert_eq!(
            parse_browse_available("browse 0.4.0 is available (running 0.3.0).\n").as_deref(),
            Some("0.4.0")
        );
    }

    #[test]
    fn inspects_web_access_package_status_and_version() {
        let dir = tempfile::tempdir().unwrap();
        let agent = dir.path();
        assert_eq!(web_status(agent), Status::Missing);

        // In settings.json, but package files are missing on disk.
        std::fs::write(
            agent.join("settings.json"),
            r#"{"packages":["npm:pi-web-access"]}"#,
        )
        .unwrap();
        assert_eq!(web_status(agent), Status::Missing);

        // Installed on disk and enabled.
        let pkg = agent.join("npm/node_modules/pi-web-access");
        std::fs::create_dir_all(&pkg).unwrap();
        std::fs::write(pkg.join("package.json"), r#"{"version":"0.48.0"}"#).unwrap();
        assert_eq!(web_status(agent), Status::Ready);
        assert_eq!(web_installed_version(agent).as_deref(), Some("0.48.0"));

        // Disabled via pi config filter.
        std::fs::write(
            agent.join("settings.json"),
            r#"{"packages":[{"source":"npm:pi-web-access","extensions":["-dist/index.js"]}]}"#,
        )
        .unwrap();
        assert_eq!(web_status(agent), Status::Disabled);

        // Re-enabled via + override.
        std::fs::write(
            agent.join("settings.json"),
            r#"{"packages":[{"source":"npm:pi-web-access","extensions":["+dist/index.js"]}]}"#,
        )
        .unwrap();
        assert_eq!(web_status(agent), Status::Ready);

        // Disabled via empty extensions array.
        std::fs::write(
            agent.join("settings.json"),
            r#"{"packages":[{"source":"npm:pi-web-access","extensions":[]}]}"#,
        )
        .unwrap();
        assert_eq!(web_status(agent), Status::Disabled);

        assert_eq!(
            parse_web_access_source("npm:pi-web-access"),
            Some(WebPackageKind::Npm { pinned: false })
        );
        assert_eq!(
            parse_web_access_source("npm:pi-web-access@0.48.0"),
            Some(WebPackageKind::Npm { pinned: true })
        );
        assert_eq!(
            parse_web_access_source("git:github.com/nicobailon/pi-web-access"),
            Some(WebPackageKind::Git {
                rel_path: PathBuf::from("github.com/nicobailon/pi-web-access"),
            })
        );
        assert_eq!(parse_web_access_source("npm:other-pkg"), None);
        assert!(is_newer_semver("0.49.0", "0.48.0"));
        assert!(!is_newer_semver("0.48.0", "0.48.0"));
        assert!(!is_newer_semver("0.47.9", "0.48.0"));
    }
}
