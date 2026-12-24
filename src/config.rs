use crate::agent;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::{env, fs};

#[derive(Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// Group used when neither AGENT_PROFILE nor a .agent-profile file applies.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub global: Option<String>,
    /// agent -> path of the official CLI, only needed when it is not on PATH.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub binaries: BTreeMap<String, PathBuf>,
    /// agent -> account -> account settings
    #[serde(default)]
    pub accounts: BTreeMap<String, BTreeMap<String, Account>>,
    /// group -> agent -> account
    #[serde(default)]
    pub groups: BTreeMap<String, BTreeMap<String, String>>,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Account {
    pub dir: PathBuf,
    /// Variables accenv would normally clear, kept for this account on purpose.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keep_env: Vec<String>,
    /// Account whose conversations and memory this one uses. None: it has its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shares_with: Option<String>,
}

pub fn home() -> Result<PathBuf, String> {
    env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| "HOME is not set".into())
}

/// Everything accenv owns lives here: config.toml, shims/ and accounts/.
pub fn root() -> Result<PathBuf, String> {
    match env::var_os("ACCENV_HOME").filter(|v| !v.is_empty()) {
        Some(p) => std::path::absolute(p).map_err(|e| e.to_string()),
        None => Ok(home()?.join(".accenv")),
    }
}

pub fn expand(p: &Path) -> Result<PathBuf, String> {
    match p.strip_prefix("~") {
        Ok(rest) => Ok(home()?.join(rest)),
        Err(_) => std::path::absolute(p).map_err(|e| e.to_string()),
    }
}

/// Names become file names and shell commands, so keep them strict.
pub fn check_name(name: &str) -> Result<(), String> {
    let ok = name.len() <= 64
        && name.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
    if ok && name != "none" {
        return Ok(());
    }
    Err(format!(
        "invalid name {name:?}: use lowercase letters, digits, '-' and '_' ('none' is reserved)"
    ))
}

/// Held while a command reads, changes and writes the configuration, so two commands
/// running at once cannot overwrite each other's changes. Released when dropped.
pub struct Lock(#[allow(dead_code)] fs::File);

pub fn lock() -> Result<Lock, String> {
    let root = root()?;
    fs::create_dir_all(&root).map_err(|e| format!("{}: {e}", root.display()))?;
    let path = root.join(".lock");
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    file.lock()
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(Lock(file))
}

impl Config {
    pub fn load() -> Result<Self, String> {
        let path = root()?.join("config.toml");
        match fs::read_to_string(&path) {
            Ok(s) => toml::from_str(&s).map_err(|e| format!("{}: {e}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    /// Write to a temp file and rename, so an agent starting meanwhile never reads half a file.
    pub fn save(&self) -> Result<(), String> {
        let root = root()?;
        fs::create_dir_all(&root).map_err(|e| format!("{}: {e}", root.display()))?;
        let text = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        let tmp = root.join(format!(".config.toml.{}", std::process::id()));
        fs::write(&tmp, text).map_err(|e| format!("{}: {e}", tmp.display()))?;
        fs::rename(&tmp, root.join("config.toml")).map_err(|e| e.to_string())
    }

    pub fn group(&self, name: &str) -> Result<&BTreeMap<String, String>, String> {
        self.groups.get(name).ok_or_else(|| {
            let known: Vec<_> = self.groups.keys().map(String::as_str).collect();
            let known = if known.is_empty() { "none yet".into() } else { known.join(", ") };
            format!("group '{name}' does not exist (groups: {known}). Create it with: accenv new {name}")
        })
    }

    pub fn account(&self, agent: &str, name: &str) -> Result<&Account, String> {
        self.accounts.get(agent).and_then(|a| a.get(name)).ok_or_else(|| {
            format!("{agent} account '{name}' does not exist. Create it with: accenv account add {agent} {name}")
        })
    }

    pub fn add_account(
        &mut self,
        agent: &str,
        name: &str,
        dir: Option<&Path>,
    ) -> Result<PathBuf, String> {
        agent::find(agent)?;
        check_name(name)?;
        if self.account(agent, name).is_ok() {
            return Err(format!("{agent} account '{name}' already exists"));
        }
        let dir = match dir {
            Some(d) => expand(d)?,
            None => root()?.join("accounts").join(agent).join(name),
        };
        if let Some((other, _)) = self
            .accounts
            .get(agent)
            .and_then(|m| m.iter().find(|(_, a)| a.dir == dir))
        {
            return Err(format!(
                "{} is already {agent} account '{other}'",
                dir.display()
            ));
        }
        private_dir(&dir)?;
        let account = Account {
            dir: dir.clone(),
            keep_env: vec![],
            shares_with: None,
        };
        self.accounts
            .entry(agent.into())
            .or_default()
            .insert(name.into(), account);
        Ok(dir)
    }
}

/// Create the directory readable only by its owner. Existing ones are left untouched.
pub fn private_dir(dir: &Path) -> Result<(), String> {
    use std::os::unix::fs::DirBuilderExt;
    if dir.is_dir() {
        return Ok(());
    }
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))
}
