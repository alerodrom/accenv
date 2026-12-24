//! Optional shared environments: accounts that see the same conversations and memory.
//! Off unless asked for. Each account keeps its own login, settings and skills, because
//! settings can choose credentials.

use crate::config::{private_dir, Config};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// What Claude Code keeps per conversation, relative to the account's folder: transcripts
/// and memory, and the copies of files that undo needs. Checked with Claude Code 2.1.358.
const SHARED: &[&str] = &["projects", "file-history"];

/// Make `name` use the conversations and memory of `with`. What `name` had is set aside.
/// Returns what to tell the user once the configuration is saved.
pub fn share(cfg: &mut Config, agent: &str, name: &str, with: &str) -> Result<String, String> {
    if agent != "claude" {
        return Err(format!("sharing works only for claude so far, not {agent}"));
    }
    let guest = cfg.account(agent, name)?.clone();
    let host = cfg.account(agent, with)?.clone();
    if name == with {
        return Err(format!("'{name}' cannot share with itself"));
    }
    if let Some(other) = guest.shares_with.as_ref().filter(|o| *o != with) {
        return Err(format!(
            "'{name}' already shares with '{other}'. First run: accenv unshare {agent} {name}"
        ));
    }
    if let Some(other) = &host.shares_with {
        return Err(format!(
            "'{with}' shares with '{other}'. Use that one: accenv share {agent} {name} {other}"
        ));
    }
    if let Some(other) = guests(cfg, agent, name).first() {
        return Err(format!(
            "'{other}' shares with '{name}', so '{name}' cannot share with another account"
        ));
    }

    // Check everything first, so a refusal changes nothing.
    let mut todo = vec![];
    for item in SHARED {
        let (path, target) = (guest.dir.join(item), host.dir.join(item));
        if links_to(&path, &target) {
            continue;
        }
        if path.is_symlink() {
            return Err(format!(
                "{} is already a link to somewhere else",
                path.display()
            ));
        }
        let aside = set_aside(&path);
        if path.exists() && exists(&aside) {
            return Err(format!(
                "{} already exists. Move it away first; accenv will not overwrite it",
                aside.display()
            ));
        }
        todo.push((path, target, aside));
    }
    if !todo.is_empty() {
        refuse_if_open(agent, name, &guest.dir)?;
    }

    for (done, (path, target, aside)) in todo.iter().enumerate() {
        if let Err(e) = link(path, target, aside) {
            for (path, target, aside) in todo[..=done].iter().rev() {
                let _ = unlink(path, target, aside);
            }
            return Err(e);
        }
    }
    set(cfg, agent, name, Some(with.into()));
    let mut text = format!(
        "{agent} account '{name}' now uses the conversations and memory of '{with}'.\n\
         Anything said in one can be read and continued from the other. Logins, settings and \
         skills stay separate.\n"
    );
    for (_, _, aside) in todo.iter().filter(|(_, _, aside)| aside.exists()) {
        text += &format!("What '{name}' had is kept in {}\n", aside.display());
    }
    text += &format!("Go back with: accenv unshare {agent} {name}");
    Ok(text)
}

/// Give `name` its own conversations back. The ones made while sharing stay with the host.
pub fn unshare(cfg: &mut Config, agent: &str, name: &str) -> Result<String, String> {
    let guest = cfg.account(agent, name)?.clone();
    let with = guest
        .shares_with
        .ok_or_else(|| format!("{agent} account '{name}' does not share with any other"))?;
    let host = cfg.account(agent, &with)?.clone();
    refuse_if_open(agent, name, &guest.dir)?;
    let mut text = String::new();
    for item in SHARED {
        let path = guest.dir.join(item);
        unlink(&path, &host.dir.join(item), &set_aside(&path))?;
        if exists(&set_aside(&path)) {
            text += &format!(
                "Note: {} was replaced by something else, so {} was left as it is\n",
                path.display(),
                set_aside(&path).display()
            );
        }
    }
    set(cfg, agent, name, None);
    text += &format!(
        "{agent} account '{name}' has its own conversations and memory again. The ones made \
         while sharing stay in '{with}'"
    );
    Ok(text)
}

/// Accounts that use the conversations of `name`.
pub fn guests(cfg: &Config, agent: &str, name: &str) -> Vec<String> {
    cfg.accounts
        .get(agent)
        .into_iter()
        .flatten()
        .filter(|(_, a)| a.shares_with.as_deref() == Some(name))
        .map(|(n, _)| n.clone())
        .collect()
}

/// Shared folders that are no longer what the configuration says, for `accenv doctor`.
pub fn problems(cfg: &Config) -> Vec<String> {
    let mut found = vec![];
    for (agent, accounts) in &cfg.accounts {
        for (name, account) in accounts {
            let Some(with) = &account.shares_with else {
                continue;
            };
            let Ok(host) = cfg.account(agent, with) else {
                found.push(format!(
                    "{agent} account '{name}' shares with '{with}', which does not exist"
                ));
                continue;
            };
            for item in SHARED {
                let (path, target) = (account.dir.join(item), host.dir.join(item));
                if !links_to(&path, &target) || !target.is_dir() {
                    found.push(format!(
                        "{} is no longer shared with '{with}'. Run: accenv unshare {agent} {name}",
                        path.display()
                    ));
                }
            }
        }
    }
    found
}

fn set(cfg: &mut Config, agent: &str, name: &str, with: Option<String>) {
    if let Some(a) = cfg.accounts.get_mut(agent).and_then(|m| m.get_mut(name)) {
        a.shares_with = with;
    }
}

fn set_aside(path: &Path) -> PathBuf {
    path.with_extension("before-sharing")
}

fn exists(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

fn links_to(path: &Path, target: &Path) -> bool {
    fs::read_link(path).is_ok_and(|t| t == target)
}

fn link(path: &Path, target: &Path, aside: &Path) -> Result<(), String> {
    private_dir(target)?;
    if exists(path) {
        fs::rename(path, aside).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    std::os::unix::fs::symlink(target, path).map_err(|e| format!("{}: {e}", path.display()))
}

/// Only removes the link accenv made, never a real folder.
fn unlink(path: &Path, target: &Path, aside: &Path) -> Result<(), String> {
    if links_to(path, target) {
        fs::remove_file(path).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    if exists(aside) && !exists(path) {
        fs::rename(aside, path).map_err(|e| format!("{}: {e}", aside.display()))?;
    }
    Ok(())
}

/// Swapping the folder under an open session would split its conversation in two. Claude
/// Code keeps a sessions/<pid>.json per open session; only the file names are read.
fn refuse_if_open(agent: &str, name: &str, dir: &Path) -> Result<(), String> {
    let Ok(entries) = fs::read_dir(dir.join("sessions")) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let file = entry.file_name();
        let Some(pid) = file.to_str().and_then(|f| f.strip_suffix(".json")) else {
            continue;
        };
        if pid.parse::<u32>().is_ok() && runs(pid, agent)? {
            return Err(format!(
                "{agent} account '{name}' has an open session (process {pid}). Close it and try again"
            ));
        }
    }
    Ok(())
}

/// Whether that process is alive and is the agent, not another program that got its number.
fn runs(pid: &str, agent: &str) -> Result<bool, String> {
    let out = Command::new("ps")
        .args(["-p", pid, "-o", "args="])
        .stderr(Stdio::null())
        .output()
        .map_err(|e| format!("cannot check for open sessions with ps: {e}"))?;
    Ok(String::from_utf8_lossy(&out.stdout).contains(agent))
}
