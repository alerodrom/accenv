//! Ask each official CLI which login every account has. accenv never opens the login
//! files: it only starts the CLI's own status command and shows a few known fields.

use crate::agent::{Agent, AGENTS};
use crate::config::Config;
use crate::launch;
use std::collections::BTreeMap;
use std::process::{Child, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(30);

pub fn print(cfg: &Config) -> Result<(), String> {
    if cfg.accounts.values().all(BTreeMap::is_empty) {
        println!("No accounts yet. Create a group with: accenv new <group>");
        return Ok(());
    }
    // Start them all at once, then collect: each one can take a second or more.
    let mut started = vec![];
    for agent in AGENTS {
        for (name, account) in cfg.accounts.get(agent.name).into_iter().flatten() {
            let child = launch::status_command(cfg, agent, account).and_then(|mut cmd| {
                cmd.stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()
                    .map_err(|e| e.to_string())
            });
            started.push((agent, name, child));
        }
    }
    let deadline = Instant::now() + LIMIT;
    let mut logins: BTreeMap<(&str, String), Vec<&str>> = BTreeMap::new();
    for (agent, name, child) in started {
        let state = match child.and_then(|c| finish(c, deadline)) {
            Ok((true, text)) => {
                let (shown, identity) = describe(&text);
                if let Some(id) = identity {
                    logins.entry((agent.name, id)).or_default().push(name);
                }
                shown
            }
            Ok((false, _)) => format!("not signed in{}", how_to_sign_in(cfg, agent, name)),
            Err(e) => format!("unknown: {e}"),
        };
        println!("{:<8} {name:<16} {state}", agent.name);
    }
    for ((agent, _), names) in logins.iter().filter(|(_, names)| names.len() > 1) {
        println!(
            "\nNote: {agent} accounts {} have the same login. If you didn't mean that, sign in \
             again in one of them and check which account the browser is using.",
            names.join(", ")
        );
    }
    Ok(())
}

/// Wait for a status command. Returns whether it succeeded, and what it printed.
fn finish(mut child: Child, deadline: Instant) -> Result<(bool, String), String> {
    while child.try_wait().map_err(|e| e.to_string())?.is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err("the official CLI did not answer in time".into());
        }
        sleep(Duration::from_millis(20));
    }
    let o = child.wait_with_output().map_err(|e| e.to_string())?;
    let mut text = String::from_utf8_lossy(&o.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&o.stderr));
    Ok((o.status.success(), text))
}

/// What to show for a signed-in account, and something that identifies its login.
/// Only known fields are used: the rest of the output could include part of a key.
fn describe(text: &str) -> (String, Option<String>) {
    let json = text.find('{').zip(text.rfind('}'));
    let json = json.and_then(|(a, b)| serde_json::from_str(text.get(a..=b)?).ok());
    let Some(json): Option<serde_json::Value> = json else {
        return ("signed in".into(), None);
    };
    let field = |name: &str| json[name].as_str().filter(|v| !v.is_empty());
    let details: Vec<_> = ["email", "orgName", "subscriptionType"]
        .into_iter()
        .filter_map(field)
        .collect();
    let identity = field("email").map(|e| format!("{e} {}", field("orgId").unwrap_or_default()));
    if details.is_empty() {
        return ("signed in".into(), identity);
    }
    (format!("signed in: {}", details.join(", ")), identity)
}

fn how_to_sign_in(cfg: &Config, agent: &Agent, account: &str) -> String {
    let group = cfg
        .groups
        .iter()
        .find(|(_, m)| m.get(agent.name).is_some_and(|a| a == account));
    match group {
        Some((group, _)) => format!(". To sign in, run: {}-{group}", agent.name),
        None => ". No group uses it".into(),
    }
}
