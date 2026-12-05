//! pi's global instructions: the context file pi loads from its agent folder into every chat.
//! Settings edits it, or links another agent's file there so both agents read one file.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Serialize;

/// pi's `loadContextFileFromDir` takes the first of these that is a file.
const NAMES: [&str; 5] = [
    "AGENTS.override.md",
    "AGENTS.md",
    "AGENTS.MD",
    "CLAUDE.md",
    "CLAUDE.MD",
];

/// Global instructions other agents read, relative to the home folder.
const OTHERS: [(&str, &str); 3] = [
    ("Shared", ".agents/AGENTS.md"),
    ("Codex", ".codex/AGENTS.md"),
    ("Claude Code", ".claude/CLAUDE.md"),
];

/// Paths start with `~` for the home folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Instructions {
    /// The file pi loads, or the one saving creates.
    pub path: String,
    /// The file `path` links to.
    pub target: Option<String>,
    /// None until the file exists.
    pub content: Option<String>,
    /// Other agents' instructions that can be linked while pi has none.
    pub others: Vec<Other>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Other {
    pub agent: &'static str,
    pub path: String,
}

fn find(agent_dir: &Path) -> Option<PathBuf> {
    NAMES
        .iter()
        .map(|name| agent_dir.join(name))
        .find(|path| path.is_file())
}

fn others(home: &Path) -> impl Iterator<Item = (&'static str, PathBuf)> {
    OTHERS
        .iter()
        .map(|&(agent, path)| (agent, home.join(path)))
        .filter(|(_, path)| path.is_file())
}

pub fn read(agent_dir: &Path, home: &Path) -> Result<Instructions> {
    let shown = |path: &Path| match path.strip_prefix(home) {
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    };
    let Some(path) = find(agent_dir) else {
        return Ok(Instructions {
            path: shown(&agent_dir.join("AGENTS.md")),
            target: None,
            content: None,
            others: others(home)
                .map(|(agent, path)| Other {
                    agent,
                    path: shown(&path),
                })
                .collect(),
        });
    };
    let raw =
        std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    let target = if path.symlink_metadata()?.is_symlink() {
        Some(shown(&std::fs::canonicalize(&path)?))
    } else {
        None
    };
    Ok(Instructions {
        path: shown(&path),
        target,
        content: Some(raw.strip_prefix('\u{feff}').unwrap_or(&raw).to_owned()),
        others: Vec::new(),
    })
}

/// Saves into the file a link points to, so the link and other agents reading it stay intact.
/// `expected` is the content the user started from, so edits made elsewhere aren't overwritten.
pub fn save(
    agent_dir: &Path,
    home: &Path,
    content: &str,
    expected: Option<&str>,
) -> Result<Instructions> {
    if read(agent_dir, home)?.content.as_deref() != expected {
        bail!("The instructions changed outside Piron. Discard your edits to load them.");
    }
    let file = match find(agent_dir) {
        Some(path) => std::fs::canonicalize(path)?,
        None => {
            std::fs::create_dir_all(agent_dir)?;
            agent_dir.join("AGENTS.md")
        }
    };
    piron_json_file::save_bytes(&file, content.as_bytes())?;
    read(agent_dir, home)
}

/// Links another agent's instructions as pi's, while pi has none.
pub fn link(agent_dir: &Path, home: &Path, agent: &str) -> Result<Instructions> {
    if let Some(path) = find(agent_dir) {
        bail!("pi already has instructions at {}.", path.display());
    }
    let Some((_, other)) = others(home).find(|(name, _)| *name == agent) else {
        bail!("{agent} has no instructions to use.");
    };
    std::fs::create_dir_all(agent_dir)?;
    let path = agent_dir.join("AGENTS.md");
    match std::os::unix::fs::symlink(&other, &path) {
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {
            bail!("{} already exists, but pi can't read it.", path.display())
        }
        result => result.with_context(|| format!("linking {}", path.display()))?,
    }
    read(agent_dir, home)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_another_agents_file_and_saves_through_the_link() {
        let home = tempfile::tempdir().unwrap();
        let home = &std::fs::canonicalize(home.path()).unwrap();
        let agent = home.join(".pi/agent");
        let shared = home.join(".agents/AGENTS.md");
        std::fs::create_dir_all(shared.parent().unwrap()).unwrap();
        std::fs::write(&shared, "Be brief.\n").unwrap();

        let none = read(&agent, home).unwrap();
        assert_eq!(none.content, None);
        assert_eq!(none.path, "~/.pi/agent/AGENTS.md");
        assert_eq!(
            none.others,
            [Other {
                agent: "Shared",
                path: "~/.agents/AGENTS.md".into()
            }]
        );
        assert!(link(&agent, home, "Codex").is_err());

        let linked = link(&agent, home, "Shared").unwrap();
        assert_eq!(linked.content.as_deref(), Some("Be brief.\n"));
        assert_eq!(linked.target.as_deref(), Some("~/.agents/AGENTS.md"));
        assert!(linked.others.is_empty());

        assert!(save(&agent, home, "Stale.\n", Some("Old.\n")).is_err());
        let saved = save(&agent, home, "Be terse.\n", Some("Be brief.\n")).unwrap();
        assert_eq!(saved.content.as_deref(), Some("Be terse.\n"));
        assert_eq!(std::fs::read_to_string(&shared).unwrap(), "Be terse.\n");
        assert!(
            agent
                .join("AGENTS.md")
                .symlink_metadata()
                .unwrap()
                .is_symlink()
        );
    }

    #[test]
    fn saving_creates_pis_file_and_prefers_its_override() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        let agent = home.join(".pi/agent");

        let created = save(&agent, home, "Use uv.\n", None).unwrap();
        assert_eq!(created.path, "~/.pi/agent/AGENTS.md");
        assert_eq!(created.content.as_deref(), Some("Use uv.\n"));

        std::fs::write(agent.join("AGENTS.override.md"), "\u{feff}Override.\n").unwrap();
        let read = read(&agent, home).unwrap();
        assert_eq!(read.path, "~/.pi/agent/AGENTS.override.md");
        assert_eq!(read.content.as_deref(), Some("Override.\n"));
    }
}
