//! Decide which group applies, then hand the process over to the official CLI.

use crate::agent::{self, Agent, Select, AGENTS};
use crate::config::{check_name, home, root, Account, Config};
use crate::shims::is_shim;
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
        let p = crate::config::expand(p)?;
        if is_shim(&p) {
            return Err(format!(
                "binaries.{} in config.toml must be the official CLI, not an accenv executable",
                agent.name
            ));
        }
        return Ok(p);
    }
    let shims = root()?.join("shims");
    let shims = shims.canonicalize().unwrap_or(shims);
    env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .filter(|d| d.canonicalize().map_or(true, |d| d != shims))
        .map(|d| d.join(agent.name))
        // The shims of another accenv folder would come back here, forever.
        .find(|f| is_executable(f) && !is_shim(f))
        .ok_or_else(|| format!("the official '{0}' CLI is not on PATH. Install it, or set binaries.{0} in config.toml", agent.name))
}

/// Is `program` a path to this agent's official CLI?
fn is_real(cfg: &Config, agent: &Agent, program: &OsString) -> bool {
    let program = Path::new(program);
    let real = real_binary(cfg, agent).and_then(|p| p.canonicalize().map_err(|e| e.to_string()));
    program.components().count() > 1
        && real.is_ok_and(|r| program.canonicalize().is_ok_and(|p| p == r))
}

fn is_executable(f: &Path) -> bool {
    fs::metadata(f).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// Point `cmd` at one account: select its directory, clear variables that would win over
/// its login. Returns the options the agent itself must be started with, if it needs any.
fn apply(cmd: &mut Command, agent: &Agent, account: &Account) -> Result<Vec<OsString>, String> {
    let options = select(cmd, agent, account)?;
    let cleared = clear_conflicting(cmd, agent, &account.keep_env);
    warn(&cleared, &format!("so {} uses its own account", agent.name));
    Ok(options)
}

/// Select an account's directory. Returns options like `apply`.
fn select(cmd: &mut Command, agent: &Agent, account: &Account) -> Result<Vec<OsString>, String> {
    // For the CLI's own default directory, select nothing: its login may be in a system
    // keyring entry that is only found that way, so selecting it would look logged out.
    let default = account.dir == home()?.join(agent.default_dir);
    if !default && !account.dir.is_dir() {
        return Err(format!(
            "account directory is missing: {}",
            account.dir.display()
        ));
    }
    let mut options = vec![];
    match agent.select {
        Select::Var(var) if default => {
            cmd.env_remove(var);
        }
        Select::Var(var) => {
            cmd.env(var, &account.dir);
        }
        Select::Flag { file_login_var, .. } if default => {
            if !account.keep_env.iter().any(|k| k == file_login_var) {
                cmd.env_remove(file_login_var);
            }
        }
        Select::Flag {
            flag,
            with,
            file_login_var,
            ..
        } => {
            cmd.env(file_login_var, "true");
            let mut option = OsString::from(format!("{flag}="));
            option.push(&account.dir);
            options.push(option);
            options.extend(with.iter().map(OsString::from));
        }
    }
    Ok(options)
}

/// Refuse options that would send the agent to another account's directory.
fn check_args(agent: &Agent, args: &[OsString]) -> Result<(), String> {
    let Select::Flag { reserved, .. } = agent.select else {
        return Ok(());
    };
    // Everything after "--" is text for the agent, not options.
    for arg in args.iter().take_while(|a| *a != "--") {
        let arg = arg.to_string_lossy();
        let Some(option) = arg.strip_prefix('-') else {
            continue;
        };
        let name = option.strip_prefix('-').unwrap_or(option);
        let name = name.split('=').next().unwrap_or(name).replace('-', "_");
        if reserved.contains(&name.as_str()) {
            return Err(format!(
                "--{name} would move {0} to another account. Name a group instead, such as {0}-<group>",
                agent.name
            ));
        }
    }
    Ok(())
}

/// Make sure an agent the group leaves out cannot find some other account, even if it is
/// started by its absolute path. Leaving its variable unset would mean the
/// CLI's default account, so point it at a folder that cannot exist or be created
/// (/dev/null is not a directory) and whose name explains the CLI's error.
fn block(cmd: &mut Command, agent: &Agent, group: &str) {
    match agent.select {
        Select::Var(var) => cmd.env(
            var,
            format!("/dev/null/accenv/{group}-has-no-{}-account", agent.name),
        ),
        // No variable selects the directory. At least keep it away from the keyring.
        Select::Flag { file_login_var, .. } => cmd.env(file_login_var, "true"),
    };
}

/// Inside a group, plain names such as `agy` must mean the group's account, wherever the
/// user put the shims on PATH.
fn shims_first(cmd: &mut Command) -> Result<(), String> {
    let shims = root()?.join("shims");
    let old = env::var_os("PATH").unwrap_or_default();
    let rest = env::split_paths(&old).filter(|d| *d != shims);
    let path = env::join_paths(std::iter::once(shims.clone()).chain(rest));
    cmd.env("PATH", path.map_err(|e| e.to_string())?);
    Ok(())
}

/// Clear the variables that would win over the account's login. Returns their names.
fn clear_conflicting(cmd: &mut Command, agent: &Agent, keep: &[String]) -> Vec<&'static str> {
    let mut cleared = vec![];
    for var in agent.conflicting {
        if env::var_os(var).is_some() && !keep.iter().any(|k| k == var) {
            cmd.env_remove(var);
            cleared.push(*var);
        }
    }
    cleared
}

/// Name the cleared variables, but never show their values.
fn warn(cleared: &[&str], why: &str) {
    if !cleared.is_empty() && env::var_os("ACCENV_QUIET").is_none() {
        eprintln!("accenv: ignoring {} {why}", cleared.join(", "));
    }
}

/// The official CLI's own command to say which login an account has.
pub fn status_command(cfg: &Config, agent: &Agent, account: &Account) -> Result<Command, String> {
    let mut cmd = Command::new(real_binary(cfg, agent)?);
    let options = select(&mut cmd, agent, account)?;
    clear_conflicting(&mut cmd, agent, &account.keep_env);
    // From a neutral folder, so no project's settings change the answer.
    cmd.args(options).args(agent.status).current_dir("/");
    Ok(cmd)
}

/// Replaces this process, so signals, exit code and terminal are the CLI's own.
pub fn run_agent(
    cfg: &Config,
    name: &str,
    explicit: Option<&str>,
    args: &[OsString],
) -> Result<(), String> {
    let r = resolve(cfg, name, explicit)?;
    let agent = agent::find(name)?;
    check_args(agent, args)?;
    let mut cmd = Command::new(&r.binary);
    let options = apply(&mut cmd, agent, cfg.account(name, &r.account)?)?;
    cmd.args(options).args(args);
    // The other agents of the group, in case this one starts them by absolute path. Their
    // conflicting variables stay: they may be there for the commands this agent runs.
    let members = cfg.group(&r.group)?;
    for other in AGENTS.iter().filter(|a| a.name != agent.name) {
        let account = members
            .get(other.name)
            .map(|a| cfg.account(other.name, a))
            .transpose()?;
        if account.is_none_or(|a| select(&mut cmd, other, a).is_err()) {
            block(&mut cmd, other, &r.group);
        }
    }
    // Agents started from this one stay in its group, even from another folder and
    // however the group was chosen. Only naming another group changes it.
    cmd.env(GROUP_VAR, &r.group);
    shims_first(&mut cmd)?;
    Err(format!("{}: {}", r.binary.display(), cmd.exec()))
}

/// Run any command (an orchestrator, a script) with the whole group applied.
pub fn run_in_group(cfg: &Config, group: &str, command: &[OsString]) -> Result<(), String> {
    let members = cfg.group(group)?;
    // An agent selected by an option needs it on its own command line.
    for agent in AGENTS {
        if matches!(agent.select, Select::Flag { .. }) && is_real(cfg, agent, &command[0]) {
            return run_agent(cfg, agent.name, Some(group), &command[1..]);
        }
    }
    let mut cmd = Command::new(&command[0]);
    cmd.args(&command[1..]).env(GROUP_VAR, group);
    for agent in AGENTS {
        match members.get(agent.name) {
            Some(account) => {
                apply(&mut cmd, agent, cfg.account(agent.name, account)?)?;
            }
            None => {
                block(&mut cmd, agent, group);
                let cleared = clear_conflicting(&mut cmd, agent, &[]);
                let why = format!("because group '{group}' has no {} account", agent.name);
                warn(&cleared, &why);
            }
        }
    }
    shims_first(&mut cmd)?;
    Err(format!("{}: {}", command[0].to_string_lossy(), cmd.exec()))
}
