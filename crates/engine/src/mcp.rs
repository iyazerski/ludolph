//! Global MCP server inspection and sign-out through `pi mcp`.
//!
//! Settings aren't tied to a project, so commands run from `/` and inspect only
//! `~/.pi/agent/mcp.json`. OAuth sign-in runs through `pi-setup.js` instead so
//! Ludolph's UI opens the browser and handles pasted redirect URLs.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::process::Command;
use url::Url;

const LIST_TIMEOUT: Duration = Duration::from_secs(60);
const LOGOUT_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpList {
    pub servers: Vec<McpServer>,
    #[serde(default)]
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServer {
    pub name: String,
    pub enabled: bool,
    pub state: McpState,
    pub transport: String,
    pub tool_count: usize,
    pub tools: Vec<String>,
    pub resources: bool,
    pub oauth: bool,
    pub has_stored_auth: bool,
    pub auth_provider: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum McpState {
    Disabled,
    Connecting,
    Connected,
    Disconnected,
    NeedsAuth,
    Failed,
    Closed,
    #[serde(other)]
    Unknown,
}

#[derive(Deserialize)]
struct PiMcpList {
    #[serde(default)]
    servers: Vec<PiMcpServer>,
    #[serde(default)]
    errors: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PiMcpServer {
    name: String,
    enabled: bool,
    state: McpState,
    transport: String,
    #[serde(default)]
    tools: Vec<String>,
    #[serde(default)]
    resources: bool,
    auth_provider: Option<String>,
    error: Option<String>,
}

/// Lists global MCP servers with their live connection state, tool counts, and OAuth metadata.
pub async fn list(program: &Path, agent_dir: &Path) -> Result<McpList> {
    let output = run(program, &["mcp", "list", "--json"], LIST_TIMEOUT).await?;
    // `pi mcp list --json` exits 1 whenever an enabled server isn't connected or a config entry is
    // invalid, while still printing the JSON report to stdout.
    let parsed: PiMcpList = match serde_json::from_slice(&output.stdout) {
        Ok(list) => list,
        Err(parse_err) => {
            if !output.status.success() {
                bail!(
                    "{}",
                    command_error(&output.stderr, &output.stdout, output.status)
                );
            }
            return Err(parse_err).context("parsing `pi mcp list --json` output");
        }
    };
    let dir = agent_dir.to_owned();
    let auth_info = tokio::task::spawn_blocking(move || read_auth_info(&dir))
        .await
        .context("reading MCP auth info")?;

    let mut servers: Vec<McpServer> = parsed
        .servers
        .into_iter()
        .map(|server| {
            let (oauth, has_stored_auth) = auth_info
                .get(&server.name)
                .copied()
                .unwrap_or((false, false));
            let tool_count = server.tools.len();
            McpServer {
                name: server.name,
                enabled: server.enabled,
                state: server.state,
                transport: server.transport,
                tool_count,
                tools: server.tools,
                resources: server.resources,
                oauth,
                has_stored_auth,
                auth_provider: server.auth_provider,
                error: server.error,
            }
        })
        .collect();
    servers.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(McpList {
        servers,
        errors: parsed.errors,
    })
}

/// Deletes stored OAuth credentials for `server` via `pi mcp logout`.
pub async fn sign_out(program: &Path, server: &str) -> Result<()> {
    let output = run(program, &["mcp", "logout", "--", server], LOGOUT_TIMEOUT).await?;
    if !output.status.success() {
        bail!(
            "{}",
            command_error(&output.stderr, &output.stdout, output.status)
        );
    }
    Ok(())
}

async fn run(program: &Path, args: &[&str], timeout: Duration) -> Result<std::process::Output> {
    let child = Command::new(program)
        .args(args)
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .with_context(|| format!("starting {}", program.display()))?;
    tokio::time::timeout(timeout, child.wait_with_output())
        .await
        .map_err(|_| anyhow!("pi mcp didn't finish in {timeout:?}"))?
        .with_context(|| format!("running {}", program.display()))
}

fn command_error(stderr: &[u8], stdout: &[u8], status: std::process::ExitStatus) -> String {
    let stderr = String::from_utf8_lossy(stderr).trim().to_owned();
    if !stderr.is_empty() {
        return stderr;
    }
    let stdout = String::from_utf8_lossy(stdout).trim().to_owned();
    if !stdout.is_empty() {
        return stdout;
    }
    format!("pi mcp exited with {status}")
}

/// Maps each server in `mcp.json` to `(uses_oauth, has_stored_auth)`.
fn read_auth_info(agent_dir: &Path) -> HashMap<String, (bool, bool)> {
    let Some(servers) = read_json_object(&agent_dir.join("mcp.json"))
        .and_then(|root| root.get("mcpServers")?.as_object().cloned())
    else {
        return HashMap::new();
    };
    let auth_states = read_json_object(&agent_dir.join("mcp-auth.json"));
    let mut info = HashMap::with_capacity(servers.len());
    for (name, config) in &servers {
        let Some(config) = config.as_object() else {
            continue;
        };
        let oauth_url = oauth_server_url(config);
        let has_stored_auth = oauth_url.is_some_and(|url| {
            auth_states
                .as_ref()
                .is_some_and(|states| has_stored_tokens(states, name, url))
        });
        info.insert(name.clone(), (oauth_url.is_some(), has_stored_auth));
    }
    info
}

fn read_json_object(path: &PathBuf) -> Option<serde_json::Map<String, Value>> {
    let text = std::fs::read_to_string(path).ok()?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    serde_json::from_str::<Value>(text)
        .ok()?
        .as_object()
        .cloned()
}

/// HTTP servers authenticate with OAuth unless `auth` or an `Authorization` header is configured.
fn oauth_server_url(config: &serde_json::Map<String, Value>) -> Option<&str> {
    if config.contains_key("auth") {
        return None;
    }
    let url = config.get("url")?.as_str()?;
    let has_auth_header = config
        .get("headers")
        .and_then(Value::as_object)
        .is_some_and(|headers| {
            headers
                .keys()
                .any(|key| key.eq_ignore_ascii_case("authorization"))
        });
    (!has_auth_header).then_some(url)
}

/// Mirrors pi's `McpOAuthCredentialStore` keys: `mcp__<namespace>|<canonical_url>` and legacy `<canonical_url>`.
fn has_stored_tokens(states: &serde_json::Map<String, Value>, name: &str, url: &str) -> bool {
    let Ok(parsed) = Url::parse(url) else {
        return false;
    };
    let legacy_key = parsed.as_str();
    let namespace = format!("mcp__{}", name.replace('-', "_"));
    let key = format!("{namespace}|{legacy_key}");
    states
        .get(&key)
        .or_else(|| states.get(legacy_key))
        .and_then(|entry| entry.get("tokens"))
        .is_some_and(Value::is_object)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_oauth_servers_and_stored_tokens() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("mcp.json"),
            serde_json::json!({
                "mcpServers": {
                    "my-sentry": { "url": "https://mcp.sentry.dev" },
                    "legacy-app": { "url": "https://legacy.example.com/mcp" },
                    "public-http": { "url": "https://public.example.com/mcp" },
                    "bearer": { "url": "https://api.example.com/mcp", "headers": { "authorization": "Bearer x" } },
                    "radius": { "url": "https://radius.example.com/mcp", "auth": { "provider": "radius" } },
                    "local": { "command": "npx", "args": ["server"] }
                }
            })
            .to_string(),
        )
        .unwrap();
        std::fs::write(
            dir.path().join("mcp-auth.json"),
            serde_json::json!({
                "mcp__my_sentry|https://mcp.sentry.dev/": { "tokens": { "access_token": "abc" } },
                "https://legacy.example.com/mcp": { "tokens": { "access_token": "old" } },
                "mcp__public_http|https://public.example.com/mcp": { "clientInformation": { "client_id": "1" } }
            })
            .to_string(),
        )
        .unwrap();

        let info = read_auth_info(dir.path());
        assert_eq!(info.get("my-sentry"), Some(&(true, true)));
        assert_eq!(info.get("legacy-app"), Some(&(true, true)));
        assert_eq!(info.get("public-http"), Some(&(true, false)));
        assert_eq!(info.get("bearer"), Some(&(false, false)));
        assert_eq!(info.get("radius"), Some(&(false, false)));
        assert_eq!(info.get("local"), Some(&(false, false)));
    }
}
