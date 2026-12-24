mod agent;
mod config;
mod launch;
mod share;
mod shims;
mod status;

use agent::AGENTS;
use clap::{CommandFactory, Parser, Subcommand};
use config::{check_name, Config};
use shims::OnPath;
use std::ffi::OsString;
use std::path::PathBuf;
use std::{env, fs, process};

#[derive(Parser)]
#[command(version, about = "Account groups for AI agent CLIs")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Create a group. Installed agents you don't mention get their own new account
    New {
        group: String,
        /// claude=<account> reuses an account; claude=none leaves the agent out
        #[arg(value_name = "AGENT=ACCOUNT")]
        members: Vec<String>,
    },
    /// Change which accounts a group uses
    Set {
        group: String,
        #[arg(value_name = "AGENT=ACCOUNT", required = true)]
        members: Vec<String>,
    },
    /// Delete a group. Its accounts and their files are kept
    Rm { group: String },
    /// List groups
    Ls {
        #[arg(long)]
        json: bool,
    },
    /// Manage accounts
    #[command(subcommand)]
    Account(AccountCmd),
    /// Let an account use another one's conversations and memory. Off unless you run this
    Share {
        agent: String,
        account: String,
        /// The account whose conversations and memory both will use
        with: String,
    },
    /// Stop sharing: the account gets its own conversations and memory back
    Unshare { agent: String, account: String },
    /// Use a group by default everywhere
    Use { group: String },
    /// Use a group in this folder and below (writes .agent-profile)
    Local { group: String },
    /// Show which account an agent would use here, and why
    Which {
        agent: String,
        #[arg(long)]
        group: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Run any command with a group applied, e.g. an orchestrator
    Exec {
        group: String,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true, required = true)]
        command: Vec<OsString>,
    },
    /// Show which login each account has, asking the official CLIs
    Status,
    /// Check the installation
    Doctor,
    /// Rewrite the executables (claude-<group>, ...) without changing any group
    Regen,
    /// Print a shell completion script, e.g. accenv completions zsh
    Completions { shell: clap_complete::Shell },
}

impl Cmd {
    /// Commands that change config.toml or the shims. They run one at a time.
    fn changes_state(&self) -> bool {
        matches!(
            self,
            Cmd::New { .. }
                | Cmd::Set { .. }
                | Cmd::Rm { .. }
                | Cmd::Use { .. }
                | Cmd::Regen
                | Cmd::Share { .. }
                | Cmd::Unshare { .. }
                | Cmd::Account(AccountCmd::Add { .. } | AccountCmd::Rm { .. })
        )
    }
}

#[derive(Subcommand)]
enum AccountCmd {
    /// Register an account, optionally adopting an existing folder in place
    Add {
        agent: String,
        name: String,
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    /// List accounts
    Ls,
    /// Forget an account. Its folder is never deleted
    Rm { agent: String, name: String },
}

fn main() {
    if let Err(e) = run() {
        eprintln!("accenv: {e}");
        process::exit(1);
    }
}

fn run() -> Result<(), String> {
    // Called by the shims. Handled before clap so every argument reaches the CLI untouched.
    let raw: Vec<OsString> = env::args_os().collect();
    if raw.get(1).is_some_and(|a| a == "__shim") && raw.len() >= 4 {
        let (agent, group) = (raw[2].to_string_lossy(), raw[3].to_string_lossy());
        let group = (!group.is_empty()).then_some(&*group);
        return launch::run_agent(&Config::load()?, &agent, group, &raw[4..]);
    }

    end_quietly_when_nobody_reads();
    let cli = Cli::parse();
    if let Cmd::Completions { shell } = cli.cmd {
        clap_complete::generate(shell, &mut Cli::command(), "accenv", &mut std::io::stdout());
        return Ok(());
    }
    // Load only after taking the lock, so no other command's change is overwritten.
    let _lock = if cli.cmd.changes_state() {
        Some(config::lock()?)
    } else {
        None
    };
    let mut cfg = Config::load()?;
    match cli.cmd {
        Cmd::New { group, members } => {
            check_name(&group)?;
            if cfg.groups.contains_key(&group) {
                return Err(format!(
                    "group '{group}' already exists. Change it with: accenv set {group} ..."
                ));
            }
            let members = parse_members(&members)?;
            // Check everything first, so a typo leaves no empty account folders behind.
            for (agent, account) in members.iter().filter(|(_, acc)| acc != "none") {
                cfg.account(agent, account)?;
            }
            cfg.groups.insert(group.clone(), Default::default());
            let mut created = vec![];
            for agent in AGENTS {
                let account = match members.iter().find(|(a, _)| a == agent.name) {
                    Some((_, acc)) => acc.clone(),
                    None if launch::real_binary(&cfg, agent).is_err() => continue,
                    None => {
                        if cfg.account(agent.name, &group).is_err() {
                            cfg.add_account(agent.name, &group, None)?;
                            created.push(format!("{}-{group}", agent.name));
                        }
                        group.clone()
                    }
                };
                assign(&mut cfg, &group, agent.name, &account)?;
            }
            if cfg.groups[&group].is_empty() {
                let known: Vec<_> = AGENTS.iter().map(|a| a.name).collect();
                return Err(format!(
                    "group '{group}' would have no agents. Install one ({}) or name an account",
                    known.join(", ")
                ));
            }
            commit(&cfg)?;
            print_group(&cfg, &group);
            if !created.is_empty() {
                println!(
                    "\nNew accounts. Run each one once to sign in: {}\n\
                     Each account has its own settings, skills, memory and history.",
                    created.join(", ")
                );
            }
            path_hint(&cfg)
        }
        Cmd::Set { group, members } => {
            cfg.group(&group)?;
            for (agent, account) in parse_members(&members)? {
                assign(&mut cfg, &group, &agent, &account)?;
            }
            commit(&cfg)?;
            print_group(&cfg, &group);
            Ok(())
        }
        Cmd::Rm { group } => {
            cfg.group(&group)?;
            cfg.groups.remove(&group);
            if cfg.global.as_ref() == Some(&group) {
                cfg.global = None;
                println!("'{group}' was the global default; there is none now");
            }
            commit(&cfg)?;
            println!("Deleted group '{group}'. Its accounts are kept (accenv account ls)");
            Ok(())
        }
        Cmd::Ls { json } => {
            if json {
                let out = serde_json::json!({ "global": cfg.global, "groups": cfg.groups });
                println!("{out:#}");
            } else if cfg.groups.is_empty() {
                println!("No groups yet. Create one with: accenv new <group>");
            } else {
                cfg.groups.keys().for_each(|g| print_group(&cfg, g));
            }
            Ok(())
        }
        Cmd::Account(AccountCmd::Add { agent, name, dir }) => {
            let dir = cfg.add_account(&agent, &name, dir.as_deref())?;
            commit(&cfg)?;
            println!("{agent} account '{name}' -> {}", dir.display());
            Ok(())
        }
        Cmd::Account(AccountCmd::Ls) => {
            for (agent, accounts) in &cfg.accounts {
                for (name, a) in accounts {
                    let shares = match &a.shares_with {
                        Some(with) => format!("  (shares conversations with {with})"),
                        None => String::new(),
                    };
                    println!("{agent:<8} {name:<16} {}{shares}", a.dir.display());
                }
            }
            Ok(())
        }
        Cmd::Account(AccountCmd::Rm { agent, name }) => {
            let account = cfg.account(&agent, &name)?;
            let dir = account.dir.clone();
            let sharing = match account.shares_with {
                Some(_) => vec![name.clone()],
                None => share::guests(&cfg, &agent, &name),
            };
            if let Some(guest) = sharing.first() {
                return Err(format!(
                    "{agent} account '{name}' shares its conversations. First run: accenv unshare {agent} {guest}"
                ));
            }
            let users: Vec<_> = cfg
                .groups
                .iter()
                .filter(|(_, m)| m.get(&agent) == Some(&name))
                .map(|(g, _)| g.as_str())
                .collect();
            if !users.is_empty() {
                return Err(format!(
                    "{agent} account '{name}' is used by: {}",
                    users.join(", ")
                ));
            }
            cfg.accounts.get_mut(&agent).map(|m| m.remove(&name));
            commit(&cfg)?;
            println!(
                "Forgot {agent} account '{name}'. Its folder is still at {}",
                dir.display()
            );
            Ok(())
        }
        Cmd::Share {
            agent,
            account,
            with,
        } => {
            agent::find(&agent)?;
            let text = share::share(&mut cfg, &agent, &account, &with)?;
            cfg.save()?;
            println!("{text}");
            Ok(())
        }
        Cmd::Unshare { agent, account } => {
            agent::find(&agent)?;
            let text = share::unshare(&mut cfg, &agent, &account)?;
            cfg.save()?;
            println!("{text}");
            Ok(())
        }
        Cmd::Use { group } => {
            cfg.group(&group)?;
            cfg.global = Some(group.clone());
            commit(&cfg)?;
            println!("Global default: {group}");
            plain_names_hint(&cfg)
        }
        Cmd::Local { group } => {
            cfg.group(&group)?;
            fs::write(launch::GROUP_FILE, format!("{group}\n"))
                .map_err(|e| format!("{}: {e}", launch::GROUP_FILE))?;
            println!("This folder now uses '{group}'");
            plain_names_hint(&cfg)
        }
        Cmd::Which { agent, group, json } => {
            let r = launch::resolve(&cfg, &agent, group.as_deref())?;
            if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&r).map_err(|e| e.to_string())?
                );
            } else {
                println!("group    {}  ({})", r.group, r.reason);
                println!(
                    "account  {}\nfolder   {}\nbinary   {}",
                    r.account,
                    r.dir.display(),
                    r.binary.display()
                );
            }
            Ok(())
        }
        Cmd::Exec { group, command } => launch::run_in_group(&cfg, &group, &command),
        Cmd::Status => status::print(&cfg),
        Cmd::Doctor => doctor(&cfg),
        Cmd::Regen => {
            let n = shims::sync(&cfg)?;
            println!(
                "Rewrote {n} executables in {}",
                config::root()?.join("shims").display()
            );
            path_hint(&cfg)
        }
        Cmd::Completions { .. } => unreachable!("handled above"),
    }
}

/// Rust ignores SIGPIPE, so `accenv status | head -1` would end in a panic message.
fn end_quietly_when_nobody_reads() {
    unsafe extern "C" {
        fn signal(signum: i32, handler: usize) -> usize;
    }
    const SIGPIPE: i32 = 13; // On Linux and macOS alike.
    const SIG_DFL: usize = 0;
    unsafe { signal(SIGPIPE, SIG_DFL) };
}

fn parse_members(items: &[String]) -> Result<Vec<(String, String)>, String> {
    let mut out: Vec<(String, String)> = vec![];
    for item in items {
        let (agent, account) = item
            .split_once('=')
            .ok_or_else(|| format!("expected agent=account, got '{item}'"))?;
        agent::find(agent)?;
        if out.iter().any(|(a, _)| a == agent) {
            return Err(format!("'{agent}' is given twice"));
        }
        out.push((agent.into(), account.into()));
    }
    Ok(out)
}

fn assign(cfg: &mut Config, group: &str, agent: &str, account: &str) -> Result<(), String> {
    if account != "none" {
        cfg.account(agent, account)?;
    }
    let members = cfg.groups.entry(group.into()).or_default();
    match account {
        "none" => members.remove(agent),
        _ => members.insert(agent.into(), account.into()),
    };
    Ok(())
}

fn commit(cfg: &Config) -> Result<(), String> {
    cfg.save()?;
    shims::sync(cfg).map(|_| ())
}

fn print_group(cfg: &Config, group: &str) {
    let star = if cfg.global.as_deref() == Some(group) {
        "  (global)"
    } else {
        ""
    };
    println!("{group}{star}");
    for (agent, account) in &cfg.groups[group] {
        println!("  {:<24} account {account}", format!("{agent}-{group}"));
    }
}

fn path_hint(cfg: &Config) -> Result<(), String> {
    if let OnPath::Missing(p) = shims::on_path(cfg)? {
        println!("\nNote: {p}. Add this at the end of ~/.zshrc or ~/.bashrc:");
        println!(
            "  export PATH=\"{}:$PATH\"",
            config::root()?.join("shims").display()
        );
    }
    Ok(())
}

/// A default group does nothing for plain names that never reach accenv.
fn plain_names_hint(cfg: &Config) -> Result<(), String> {
    if let OnPath::After(note) = shims::on_path(cfg)? {
        println!("Note: {note}");
    }
    Ok(())
}

fn doctor(cfg: &Config) -> Result<(), String> {
    let mut bad = 0;
    let mut report = |ok: bool, text: String| {
        println!("{} {text}", if ok { "ok  " } else { "FAIL" });
        bad += !ok as u32;
    };
    match shims::on_path(cfg)? {
        OnPath::First => report(true, "shims come first on PATH".into()),
        OnPath::After(note) => report(true, note),
        OnPath::Missing(p) => report(false, p),
    }
    let problems = shims::problems(cfg)?;
    if problems.is_empty() {
        report(true, "executables are up to date".into());
    }
    for p in problems {
        report(false, p);
    }
    for p in share::problems(cfg) {
        report(false, p);
    }
    for agent in AGENTS {
        match launch::real_binary(cfg, agent) {
            Ok(p) => report(p.is_file(), format!("{}: {}", agent.name, p.display())),
            Err(_) if !cfg.groups.values().any(|m| m.contains_key(agent.name)) => report(
                true,
                format!("{}: not installed, no group uses it", agent.name),
            ),
            Err(e) => report(false, e),
        }
    }
    for (group, members) in &cfg.groups {
        for (agent, account) in members {
            match cfg.account(agent, account) {
                Ok(a) => report(
                    a.dir.is_dir(),
                    format!("{agent}-{group}: {}", a.dir.display()),
                ),
                Err(e) => report(false, format!("{agent}-{group}: {e}")),
            }
        }
    }
    if bad > 0 {
        Err(format!("{bad} problem(s) found"))
    } else {
        Ok(())
    }
}
