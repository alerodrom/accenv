//! Acceptance tests. They use fake CLIs that print which account they started with,
//! in a temporary HOME, never the real accounts of whoever runs them.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use tempfile::TempDir;

struct Machine {
    tmp: TempDir,
}

impl Machine {
    fn new() -> Self {
        let m = Machine {
            tmp: TempDir::new().unwrap(),
        };
        for d in ["home", "bin", "repo/sub"] {
            fs::create_dir_all(m.path(d)).unwrap();
        }
        for (agent, var) in [("claude", "CLAUDE_CONFIG_DIR"), ("codex", "CODEX_HOME")] {
            m.executable(
                &format!("bin/{agent}"),
                &format!(
                    "#!/bin/sh\nsleep 0.0$(($$ % 5))\necho \"dir=${{{var}-unset}} key=$ANTHROPIC_API_KEY$OPENAI_API_KEY group=$AGENT_PROFILE args=$*\"\n[ \"$1\" = spawn ] && shift && exec \"$@\"\n[ \"$1\" = fail ] && exit 42\nexit 0\n"
                ),
            );
        }
        m
    }
    fn path(&self, p: &str) -> PathBuf {
        self.tmp.path().canonicalize().unwrap().join(p)
    }
    fn executable(&self, p: &str, text: &str) {
        fs::write(self.path(p), text).unwrap();
        fs::set_permissions(self.path(p), fs::Permissions::from_mode(0o755)).unwrap();
    }
    /// A process started directly, without a shell, the way an orchestrator would.
    fn process(&self, program: &Path, args: &[&str], cwd: &str) -> Command {
        let mut c = Command::new(program);
        c.args(args)
            .current_dir(self.path(cwd))
            .env_clear()
            .env("HOME", self.path("home"));
        c.env(
            "PATH",
            format!(
                "{}:{}:/usr/bin:/bin",
                self.path("home/.accenv/shims").display(),
                self.path("bin").display()
            ),
        );
        c
    }
    fn accenv(&self, args: &[&str]) -> Output {
        self.process(accenv_bin(), args, "repo").output().unwrap()
    }
    fn ok(&self, args: &[&str]) -> String {
        let o = self.accenv(args);
        assert!(o.status.success(), "{args:?}: {}", err(&o));
        out(&o)
    }
    fn shim(&self, name: &str) -> PathBuf {
        self.path("home/.accenv/shims").join(name)
    }
    fn launch(&self, name: &str, args: &[&str], cwd: &str) -> Command {
        self.process(&self.shim(name), args, cwd)
    }
    fn account(&self, agent: &str, name: &str) -> String {
        format!(
            "dir={} ",
            self.path("home/.accenv/accounts")
                .join(agent)
                .join(name)
                .display()
        )
    }
    fn three_groups(&self) {
        self.ok(&["new", "work"]);
        self.ok(&["new", "personal"]);
        self.ok(&["new", "project-x", "codex=personal"]);
    }
}
fn accenv_bin() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_accenv"))
}
fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into()
}
fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into()
}

#[test]
fn in_the_project_x_folder_codex_uses_the_personal_account() {
    let m = Machine::new();
    m.three_groups();
    m.ok(&["use", "work"]);
    m.ok(&["local", "project-x"]);
    let codex = out(&m.launch("codex", &[], "repo/sub").output().unwrap());
    assert!(codex.contains(&m.account("codex", "personal")), "{codex}");
    let claude = out(&m.launch("claude", &[], "repo/sub").output().unwrap());
    assert!(
        claude.contains(&m.account("claude", "project-x")),
        "{claude}"
    );
    let outside = out(&m.launch("codex", &[], "home").output().unwrap());
    assert!(outside.contains(&m.account("codex", "work")), "{outside}");
}

#[test]
fn work_and_personal_at_the_same_time_never_mix() {
    let m = Machine::new();
    m.three_groups();
    let processes: Vec<_> = (0..60)
        .map(|i| {
            let g = if i % 2 == 0 { "work" } else { "personal" };
            let mut c = m.launch(&format!("claude-{g}"), &[], "repo");
            (g, c.stdout(std::process::Stdio::piped()).spawn().unwrap())
        })
        .collect();
    for (g, p) in processes {
        let s = out(&p.wait_with_output().unwrap());
        assert!(s.contains(&m.account("claude", g)), "{g}: {s}");
    }
}

#[test]
fn a_stray_api_key_does_not_get_through() {
    let m = Machine::new();
    m.three_groups();
    let o = m
        .launch("claude-work", &[], "repo")
        .env("ANTHROPIC_API_KEY", "stray")
        .output()
        .unwrap();
    assert!(out(&o).contains("key= "), "{}", out(&o));
    assert!(
        err(&o).contains("ANTHROPIC_API_KEY") && !err(&o).contains("stray"),
        "{}",
        err(&o)
    );
}

#[test]
fn a_missing_group_fails_and_uses_no_other_account() {
    let m = Machine::new();
    m.three_groups();
    m.ok(&["use", "work"]);
    fs::write(m.path("repo/.agent-profile"), "ghost\n").unwrap();
    let o = m.launch("claude", &[], "repo").output().unwrap();
    assert!(!o.status.success() && out(&o).is_empty());
    assert!(err(&o).contains("'ghost' does not exist"), "{}", err(&o));
}

#[test]
fn with_no_group_chosen_it_fails_instead_of_guessing() {
    let m = Machine::new();
    m.three_groups();
    let o = m.launch("claude", &[], "repo").output().unwrap();
    assert!(!o.status.success() && out(&o).is_empty());
}

#[test]
fn never_touches_credentials() {
    let m = Machine::new();
    let mine = m.path("home/.claude-personal");
    fs::create_dir_all(&mine).unwrap();
    let cred = mine.join(".credentials.json");
    fs::write(&cred, "SECRET").unwrap();
    let before = fs::metadata(&cred).unwrap().modified().unwrap();
    // No read permission, to also check that accenv never needs it (does not apply to root).
    fs::set_permissions(&cred, fs::Permissions::from_mode(0o000)).unwrap();
    m.ok(&[
        "account",
        "add",
        "claude",
        "personal",
        "--dir",
        "~/.claude-personal",
    ]);
    m.ok(&["new", "personal"]);
    let s = out(&m.launch("claude-personal", &[], "repo").output().unwrap());
    assert!(s.contains(&format!("dir={} ", mine.display())), "{s}");
    m.ok(&["rm", "personal"]);
    m.ok(&["account", "rm", "claude", "personal"]);
    assert_eq!(fs::metadata(&cred).unwrap().modified().unwrap(), before);
    let copy = Command::new("grep")
        .args(["-r", "SECRET"])
        .arg(m.path("home/.accenv"))
        .output()
        .unwrap();
    assert!(copy.stdout.is_empty(), "{}", out(&copy));
}

#[test]
fn groups_are_created_changed_and_deleted_whenever_you_want() {
    let m = Machine::new();
    m.ok(&["new", "new-client"]);
    assert!(m.shim("claude-new-client").exists() && m.shim("codex-new-client").exists());
    m.ok(&["account", "add", "codex", "other"]);
    m.ok(&["set", "new-client", "codex=other", "claude=none"]);
    assert!(!m.shim("claude-new-client").exists());
    let s = out(&m.launch("codex-new-client", &[], "repo").output().unwrap());
    assert!(s.contains(&m.account("codex", "other")), "{s}");
    m.ok(&["rm", "new-client"]);
    assert!(!m.shim("codex-new-client").exists());
    assert!(
        m.path("home/.accenv/accounts/claude/new-client").is_dir(),
        "deleting a group never deletes accounts"
    );
}

#[test]
fn a_mistyped_group_leaves_nothing_half_done() {
    let m = Machine::new();
    assert!(!m.accenv(&["new", "x", "claude=missing"]).status.success());
    assert!(!m.accenv(&["new", "x", "codex=missing"]).status.success());
    assert!(!m.path("home/.accenv/accounts").exists());
    assert!(!m.accenv(&["new", "../outside"]).status.success());
    assert!(!m.accenv(&["new", "x", "antigravity=work"]).status.success());
    assert!(m.ok(&["ls"]).contains("No groups yet"));
}

#[test]
fn the_usual_default_account_keeps_working() {
    let m = Machine::new();
    m.ok(&["account", "add", "claude", "work", "--dir", "~/.claude"]);
    m.ok(&["new", "work"]);
    let o = m
        .launch("claude-work", &[], "repo")
        .env("CLAUDE_CONFIG_DIR", "/other")
        .output()
        .unwrap();
    assert!(out(&o).contains("dir=unset"), "{}", out(&o));
}

#[test]
fn an_agent_started_by_another_stays_in_the_same_group() {
    let m = Machine::new();
    m.three_groups();
    m.ok(&["use", "work"]);
    let s = out(&m
        .launch("claude-project-x", &["spawn", "codex"], "repo")
        .output()
        .unwrap());
    assert!(
        s.contains(&m.account("claude", "project-x"))
            && s.contains(&m.account("codex", "personal")),
        "{s}"
    );
}

#[test]
fn an_agent_keeps_its_group_in_other_folders_however_it_was_chosen() {
    let m = Machine::new();
    m.three_groups();
    m.ok(&["use", "work"]);
    m.ok(&["local", "project-x"]);
    fs::create_dir_all(m.path("other")).unwrap();
    fs::write(m.path("other/.agent-profile"), "personal\n").unwrap();
    let elsewhere = |command: &str| format!("cd '{}' && {command}", m.path("other").display());
    let run = |cwd: &str, command: &str| {
        let args = ["spawn", "sh", "-c", &elsewhere(command)];
        out(&m.launch("claude", &args, cwd).output().unwrap())
    };
    // Chosen by the folder.
    let s = run("repo", "codex");
    assert!(s.contains(&m.account("claude", "project-x")), "{s}");
    assert_eq!(s.matches("group=project-x ").count(), 2, "{s}");
    // Chosen by the global default.
    let s = run("home", "codex");
    assert!(s.contains(&m.account("codex", "work")), "{s}");
    // Naming a group still changes it on purpose.
    let s = run("repo", "claude-personal");
    assert!(s.contains(&m.account("claude", "personal")), "{s}");
}

#[test]
fn exec_applies_the_group_even_when_the_orchestrator_uses_the_absolute_path() {
    let m = Machine::new();
    m.three_groups();
    let s = m.ok(&[
        "exec",
        "project-x",
        "--",
        m.path("bin/codex").to_str().unwrap(),
        "--flag",
    ]);
    assert!(
        s.contains(&m.account("codex", "personal")) && s.contains("args=--flag"),
        "{s}"
    );
}

#[test]
fn exec_blocks_an_agent_the_group_leaves_out() {
    let m = Machine::new();
    m.ok(&["account", "add", "codex", "work", "--dir", "~/.codex"]);
    m.ok(&["new", "client-x", "codex=none"]);
    let real_codex = m.path("bin/codex");
    let args = ["exec", "client-x", "--", real_codex.to_str().unwrap()];
    // With or without an account folder already chosen in the environment.
    for inherited in [None, Some("/someone/else")] {
        let mut c = m.process(accenv_bin(), &args, "repo");
        c.env("OPENAI_API_KEY", "stray");
        if let Some(dir) = inherited {
            c.env("CODEX_HOME", dir);
        }
        let o = c.output().unwrap();
        let s = out(&o);
        assert!(
            !s.contains("dir=unset"),
            "would use the default account: {s}"
        );
        assert!(!s.contains("/someone/else"), "{s}");
        assert!(s.contains("key= "), "the stray key got through: {s}");
        assert!(!err(&o).contains("stray"), "{}", err(&o));
        // The folder it gets says why, and nothing can ever be created there.
        let dir = s
            .split("dir=")
            .nth(1)
            .and_then(|r| r.split(' ').next())
            .unwrap();
        assert!(dir.contains("client-x-has-no-codex-account"), "{s}");
        assert!(fs::create_dir_all(dir).is_err(), "{dir} can be created");
    }
}

#[test]
fn an_unreadable_group_variable_fails_instead_of_being_ignored() {
    use std::os::unix::ffi::OsStrExt;
    let m = Machine::new();
    m.three_groups();
    m.ok(&["use", "work"]);
    let o = m
        .launch("claude", &[], "repo")
        .env(
            "AGENT_PROFILE",
            std::ffi::OsStr::from_bytes(b"personal\xff"),
        )
        .output()
        .unwrap();
    assert!(!o.status.success() && out(&o).is_empty(), "{}", out(&o));
    assert!(err(&o).contains("AGENT_PROFILE"), "{}", err(&o));
}

#[test]
fn arguments_and_exit_code_pass_through_untouched() {
    let m = Machine::new();
    m.three_groups();
    let o = m
        .launch(
            "claude-work",
            &["fail", "--help", "two words", "$HOME"],
            "repo",
        )
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(42));
    assert!(
        out(&o).contains("args=fail --help two words $HOME"),
        "{}",
        out(&o)
    );
}

#[test]
fn which_explains_the_decision_as_json() {
    let m = Machine::new();
    m.three_groups();
    m.ok(&["local", "project-x"]);
    let v: serde_json::Value = serde_json::from_str(&m.ok(&["which", "codex", "--json"])).unwrap();
    assert_eq!(
        (v["group"].as_str(), v["account"].as_str()),
        (Some("project-x"), Some("personal"))
    );
    assert!(v["reason"].as_str().unwrap().ends_with(".agent-profile"));
}

#[test]
fn many_changes_at_once_lose_none() {
    let m = Machine::new();
    let n = 24;
    let children: Vec<_> = (0..n)
        .map(|i| {
            let group = format!("g{i}");
            let mut c = m.process(accenv_bin(), &["new", &group], "repo");
            c.stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::piped());
            (group, c.spawn().unwrap())
        })
        .collect();
    for (g, child) in children {
        let o = child.wait_with_output().unwrap();
        assert!(o.status.success(), "{g}: {}", err(&o));
    }
    let v: serde_json::Value = serde_json::from_str(&m.ok(&["ls", "--json"])).unwrap();
    for i in 0..n {
        let g = format!("g{i}");
        assert!(v["groups"][&g].is_object(), "group {g} was lost: {v}");
        assert!(
            m.shim(&format!("claude-{g}")).exists(),
            "executable claude-{g} is missing"
        );
        assert!(
            m.shim(&format!("codex-{g}")).exists(),
            "executable codex-{g} is missing"
        );
    }
}

#[test]
fn doctor_reports_executables_that_run_an_accenv_that_is_gone() {
    let m = Machine::new();
    // An accenv installed somewhere else and later deleted (e.g. uninstalled).
    fs::create_dir_all(m.path("old")).unwrap();
    let old = m.path("old/accenv");
    fs::copy(accenv_bin(), &old).unwrap();
    // Linux refuses to run a file another thread's child still holds open for writing
    // (ETXTBSY). Other tests spawn processes in parallel, so retry that error only.
    let o = (0..50)
        .find_map(
            |_| match m.process(&old, &["new", "work"], "repo").output() {
                Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                    None
                }
                r => Some(r.unwrap()),
            },
        )
        .expect("the copied accenv stayed busy");
    assert!(o.status.success(), "{}", err(&o));
    fs::remove_file(&old).unwrap();

    let o = m.accenv(&["doctor"]);
    assert!(!o.status.success(), "doctor should fail: {}", out(&o));
    let all = format!("{}{}", out(&o), err(&o));
    assert!(
        all.contains(old.to_str().unwrap()),
        "must say which accenv they run: {all}"
    );
    assert!(all.contains("accenv regen"), "must explain the fix: {all}");

    m.ok(&["regen"]);
    let o = m.accenv(&["doctor"]);
    assert!(
        o.status.success(),
        "after regen doctor should pass: {}{}",
        out(&o),
        err(&o)
    );
}

#[test]
fn regen_rewrites_the_executables_without_changing_groups() {
    let m = Machine::new();
    m.three_groups();
    m.ok(&["use", "work"]);
    let config = m.path("home/.accenv/config.toml");
    let before = fs::read(&config).unwrap();
    fs::remove_file(m.shim("claude-work")).unwrap();
    m.executable(
        "home/.accenv/shims/codex-leftover",
        "#!/bin/sh\n# generated by accenv\nexit 0\n",
    );
    m.executable("home/.accenv/shims/mine", "#!/bin/sh\necho mine\n");

    m.ok(&["regen"]);

    assert_eq!(
        fs::read(&config).unwrap(),
        before,
        "regen must not touch the configuration"
    );
    let s = out(&m.launch("claude-work", &[], "repo").output().unwrap());
    assert!(s.contains(&m.account("claude", "work")), "{s}");
    assert!(
        !m.shim("codex-leftover").exists(),
        "must remove its own executables that are no longer needed"
    );
    assert!(
        m.shim("mine").exists(),
        "never deletes files it did not write"
    );
}

#[test]
fn completion_for_zsh_and_bash() {
    let m = Machine::new();
    let zsh = m.ok(&["completions", "zsh"]);
    assert!(zsh.starts_with("#compdef accenv"), "{zsh}");
    assert!(zsh.contains("regen") && zsh.contains("doctor"), "{zsh}");
    let bash = m.ok(&["completions", "bash"]);
    assert!(bash.contains("complete -F _accenv"), "{bash}");
    assert!(!m.accenv(&["completions", "fake-shell"]).status.success());
}

/// Variables that, according to the official docs, can override the account's login.
const CLAUDE_OVERRIDES: &[&str] = &[
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_AUTH_TOKEN",
    "ANTHROPIC_BASE_URL",
    "ANTHROPIC_CUSTOM_HEADERS",
    "ANTHROPIC_PROFILE",
    "ANTHROPIC_CONFIG_DIR",
    "ANTHROPIC_FEDERATION_RULE_ID",
    "ANTHROPIC_ORGANIZATION_ID",
    "ANTHROPIC_AWS_API_KEY",
    "CLAUDE_CODE_OAUTH_TOKEN",
    "CLAUDE_CODE_OAUTH_REFRESH_TOKEN",
    "CLAUDE_CODE_USE_BEDROCK",
    "CLAUDE_CODE_USE_VERTEX",
    "CLAUDE_CODE_USE_FOUNDRY",
    "CLAUDE_CODE_USE_MANTLE",
    "CLAUDE_CODE_USE_ANTHROPIC_AWS",
    "CLAUDE_CODE_USE_ANTHROPIC_GOOGLE_CLOUD",
];
const CODEX_OVERRIDES: &[&str] = &[
    "OPENAI_API_KEY",
    "OPENAI_BASE_URL",
    "CODEX_API_KEY",
    "CODEX_ACCESS_TOKEN",
    "OPENAI_FEDERATION_RULE_ID",
    "OPENAI_IDENTITY_TOKEN_FILE",
];

#[test]
fn no_documented_variable_overrides_the_login() {
    let m = Machine::new();
    m.three_groups();
    for (agent, vars) in [("claude", CLAUDE_OVERRIDES), ("codex", CODEX_OVERRIDES)] {
        let mut c = m.launch(&format!("{agent}-work"), &["spawn", "env"], "repo");
        for v in vars {
            c.env(v, "stray-value");
        }
        let o = c.output().unwrap();
        assert!(o.status.success(), "{}", err(&o));
        for v in vars {
            assert!(
                !out(&o).contains(&format!("{v}=")),
                "{agent}: {v} reached the CLI"
            );
            assert!(
                err(&o).contains(v),
                "{agent}: no warning about {v}: {}",
                err(&o)
            );
        }
        assert!(!err(&o).contains("stray-value"), "never shows the value");
    }
}
