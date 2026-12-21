//! Decide which group applies, then hand the process over to the official CLI.

use crate::agent::{self, Agent, AGENTS};
use crate::config::{check_name, home, root, Account, Config};
use serde::Serialize;
use std::ffi::OsString;
use std::os::unix::{fs::PermissionsExt, process::CommandExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

pub const GROUP_VAR: &str = "AGENT_PROFILE";
pub const GROUP_FILE: &str = ".agent-profile";

/// Explicit name > AGENT_PROFILE > nearest .agent-profile > global. Never guesses.
pub fn pick_group(cfg: &Config, explicit: Option<&str>) -> Result<(String, String), String> {
    let (name, reason) = if let Some(g) = explicit {
        (g.to_string(), "named explicitly".to_string())
    } else if let Some(g) = env::var_os(GROUP_VAR).filter(|g| !g.is_empty()) {
        // Ignoring a damaged value would fall through to some other group.
        let g = g
            .into_string()
            .map_err(|g| format!("{GROUP_VAR} is not a valid group name: {g:?}"))?;
        (g, format!("{GROUP_VAR} variable"))
    } else if let Some((g, file)) = group_file()? {
        (g, file.display().to_string())
    } else if let Some(g) = &cfg.global {
        (g.clone(), "global default".into())
    } else {
        return Err(
            "no group applies here. Choose one with 'accenv local <group>' or 'accenv use <group>'"
                .into(),
        );
    };
    cfg.group(&name)
        .map_err(|e| format!("{e} [from: {reason}]"))?;
    Ok((name, reason))
}

fn group_file() -> Result<Option<(String, PathBuf)>, String> {
    let cwd = env::current_dir().map_err(|e| format!("current directory: {e}"))?;
    for dir in cwd.ancestors() {
        let file = dir.join(GROUP_FILE);
        match fs::read_to_string(&file) {
            Ok(text) => {
                // The file may come from a cloned repo: it can only name a group.
                let name = text.trim().to_string();
                check_name(&name).map_err(|e| format!("{}: {e}", file.display()))?;
                return Ok(Some((name, file)));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("{}: {e}", file.display())),
        }
    }
    Ok(None)
}

#[derive(Serialize)]
pub struct Resolved {
    pub agent: String,
    pub group: String,
    pub account: String,
    pub dir: PathBuf,
    pub binary: PathBuf,
    pub reason: String,
}

pub fn resolve(cfg: &Config, agent_name: &str, explicit: Option<&str>) -> Result<Resolved, String> {
    let agent = agent::find(agent_name)?;
    let (group, reason) = pick_group(cfg, explicit)?;
    let account = cfg
        .group(&group)?
        .get(agent_name)
        .ok_or_else(|| format!("group '{group}' has no {agent_name} account. Set one with: accenv set {group} {agent_name}=<account>"))?;
    let dir = cfg.account(agent_name, account)?.dir.clone();
    Ok(Resolved {
        agent: agent_name.into(),
        group,
        account: account.clone(),
        dir,
        binary: real_binary(cfg, agent)?,
        reason,
    })
}

/// The official CLI: first match on PATH that is not one of our own shims.
pub fn real_binary(cfg: &Config, agent: &Agent) -> Result<PathBuf, String> {
    if let Some(p) = cfg.binaries.get(agent.name) {
        return crate::config::expand(p);
    }
    let shims = root()?.join("shims");
    let shims = shims.canonicalize().unwrap_or(shims);
    env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .filter(|d| d.canonicalize().map_or(true, |d| d != shims))
        .map(|d| d.join(agent.name))
        .find(|f| is_executable(f))
        .ok_or_else(|| format!("the official '{0}' CLI is not on PATH. Install it, or set binaries.{0} in config.toml", agent.name))
}

fn is_executable(f: &Path) -> bool {
    fs::metadata(f).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// Point `cmd` at one account: set its directory, clear variables that would win over its login.
fn apply(cmd: &mut Command, agent: &Agent, account: &Account) -> Result<(), String> {
    // For the CLI's own default directory, leave the variable unset: on macOS
    // Claude Code keys its Keychain entry to it, so setting it would look logged out.
    if account.dir == home()?.join(agent.default_dir) {
        cmd.env_remove(agent.dir_var);
    } else {
        if !account.dir.is_dir() {
            return Err(format!(
                "account directory is missing: {}",
                account.dir.display()
            ));
        }
        cmd.env(agent.dir_var, &account.dir);
    }
    clear_conflicting(
        cmd,
        agent,
        &account.keep_env,
        &format!("so {} uses its own account", agent.name),
    );
    Ok(())
}

/// Make sure an agent the group leaves out cannot start with some other account, even
/// if it is started by its absolute path. Leaving its variable unset would mean the
/// CLI's default account, so point it at a folder that cannot exist or be created
/// (/dev/null is not a directory) and whose name explains the CLI's error.
fn block(cmd: &mut Command, agent: &Agent, group: &str) {
    cmd.env(
        agent.dir_var,
        format!("/dev/null/accenv/{group}-has-no-{}-account", agent.name),
    );
    clear_conflicting(
        cmd,
        agent,
        &[],
        &format!("because group '{group}' has no {} account", agent.name),
    );
}

/// Clear the variables that would win over the account's login, naming them but never
/// showing their values.
fn clear_conflicting(cmd: &mut Command, agent: &Agent, keep: &[String], why: &str) {
    let mut cleared = vec![];
    for var in agent.conflicting {
        if env::var_os(var).is_some() && !keep.iter().any(|k| k == var) {
            cmd.env_remove(var);
            cleared.push(*var);
        }
    }
    if !cleared.is_empty() && env::var_os("ACCENV_QUIET").is_none() {
        eprintln!("accenv: ignoring {} {why}", cleared.join(", "));
    }
}

/// Replaces this process, so signals, exit code and terminal are the CLI's own.
pub fn run_agent(
    cfg: &Config,
    name: &str,
    explicit: Option<&str>,
    args: &[OsString],
) -> Result<(), String> {
    let r = resolve(cfg, name, explicit)?;
    let mut cmd = Command::new(&r.binary);
    cmd.args(args);
    apply(&mut cmd, agent::find(name)?, cfg.account(name, &r.account)?)?;
    // Agents started from this one stay in its group, even from another folder and
    // however the group was chosen. Only naming another group changes it.
    cmd.env(GROUP_VAR, &r.group);
    Err(format!("{}: {}", r.binary.display(), cmd.exec()))
}

/// Run any command (an orchestrator, a script) with the whole group applied.
pub fn run_in_group(cfg: &Config, group: &str, command: &[OsString]) -> Result<(), String> {
    let members = cfg.group(group)?;
    let mut cmd = Command::new(&command[0]);
    cmd.args(&command[1..]).env(GROUP_VAR, group);
    for agent in AGENTS {
        match members.get(agent.name) {
            Some(account) => apply(&mut cmd, agent, cfg.account(agent.name, account)?)?,
            None => block(&mut cmd, agent, group),
        }
    }
    let mut path = vec![root()?.join("shims")];
    path.extend(env::split_paths(&env::var_os("PATH").unwrap_or_default()));
    cmd.env("PATH", env::join_paths(path).map_err(|e| e.to_string())?);
    Err(format!("{}: {}", command[0].to_string_lossy(), cmd.exec()))
}
