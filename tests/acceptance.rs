//! Acceptance tests. They use fake CLIs that print which account they started with,
//! in a temporary HOME, never the real accounts of whoever runs them.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use tempfile::TempDir;

/// Antigravity's CLI takes its folder as an option, not a variable (the last one wins),
/// and keeps its login in the system keyring unless told to use a file in that folder.
const FAKE_AGY: &str = r#"#!/bin/sh
dir=unset
while :; do
  case "$1" in
    --gemini_dir=*) dir=${1#*=}; shift ;;
    --no-server) shift ;;
    *) break ;;
  esac
done
for a in "$@"; do case "$a" in --gemini_dir=*) dir=${a#*=} ;; esac; done
login=keyring
[ -n "$AGY_CLI_FORCE_FILE_TOKEN_STORAGE" ] && login=file
echo "dir=$dir login=$login group=$AGENT_PROFILE args=$*"
[ "$1" = spawn ] && shift && exec "$@"
exit 0
"#;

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
        m.executable("bin/agy", FAKE_AGY);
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
    // Not in the docs, but seen to change the login with the real CLI.
    "CLAUDE_SECURESTORAGE_CONFIG_DIR",
    "CLAUDE_CODE_OAUTH_TOKEN_FILE_DESCRIPTOR",
    "CLAUDE_CODE_API_KEY_FILE_DESCRIPTOR",
    "CLAUDE_CODE_PROVIDER_MANAGED_BY_HOST",
    "ANTHROPIC_UNIX_SOCKET",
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

const AGY_OVERRIDES: &[&str] = &["AGY_ADC_AUTH", "GEMINI_API_KEY", "GOOGLE_GEMINI_BASE_URL"];

#[test]
fn each_antigravity_account_has_its_own_folder_and_stays_out_of_the_keyring() {
    let m = Machine::new();
    m.three_groups();
    m.ok(&["use", "work"]);
    for (shim, account) in [("agy-personal", "personal"), ("agy", "work")] {
        let o = m
            .launch(shim, &["-p", "two words"], "repo")
            .output()
            .unwrap();
        let s = out(&o);
        assert!(s.contains(&m.account("agy", account)), "{s}");
        assert!(s.contains("login=file"), "{s}");
        assert!(s.contains("args=-p two words"), "{s}");
    }
    // Another agent starting it stays in the same group.
    let s = out(&m
        .launch("claude-personal", &["spawn", "agy"], "repo")
        .output()
        .unwrap());
    assert!(s.contains(&m.account("agy", "personal")), "{s}");
}

#[test]
fn the_usual_antigravity_login_keeps_working() {
    let m = Machine::new();
    m.ok(&["account", "add", "agy", "work", "--dir", "~/.gemini"]);
    m.ok(&["new", "work"]);
    m.ok(&["new", "personal"]);
    // Its login is in the keyring, so it must start exactly like the plain CLI...
    let s = out(&m.launch("agy-work", &["-c"], "repo").output().unwrap());
    assert!(
        s.contains("dir=unset login=keyring") && s.contains("args=-c"),
        "{s}"
    );
    // ...even when started from an account that keeps its login in a file.
    let args = ["spawn", "agy-work"];
    let s = out(&m.launch("agy-personal", &args, "repo").output().unwrap());
    assert!(s.contains("dir=unset login=keyring"), "{s}");
}

#[test]
fn an_option_cannot_move_antigravity_to_another_account() {
    let m = Machine::new();
    m.three_groups();
    for args in [
        &["--gemini_dir=/other"][..],
        &["-gemini_dir", "/other"],
        &["-p", "hi", "--gemini-dir=/other"],
        &["--app_data_dir=/other"],
    ] {
        let o = m.launch("agy-work", args, "repo").output().unwrap();
        assert!(!o.status.success() && out(&o).is_empty(), "{}", out(&o));
        assert!(err(&o).contains("_dir"), "{}", err(&o));
    }
}

#[test]
fn exec_covers_antigravity_started_by_its_absolute_path() {
    let m = Machine::new();
    m.three_groups();
    m.ok(&["new", "no-agy", "agy=none"]);
    let real = m.path("bin/agy");
    let real = real.to_str().unwrap();
    let s = m.ok(&["exec", "personal", "--", real, "-c"]);
    assert!(s.contains(&m.account("agy", "personal")), "{s}");
    let o = m.accenv(&["exec", "no-agy", "--", real]);
    assert!(!o.status.success() && out(&o).is_empty(), "{}", out(&o));
    // A program that starts it by absolute path cannot be given the account's folder,
    // but it must not reach the login in the keyring either.
    for group in ["personal", "no-agy"] {
        let s = m.ok(&["exec", group, "--", "sh", "-c", real]);
        assert!(!s.contains("login=keyring"), "{group}: {s}");
    }
}

#[test]
fn no_documented_variable_overrides_the_antigravity_login() {
    let m = Machine::new();
    m.three_groups();
    let mut c = m.launch("agy-work", &["spawn", "env"], "repo");
    for v in AGY_OVERRIDES {
        c.env(v, "stray-value");
    }
    let o = c.output().unwrap();
    assert!(o.status.success(), "{}", err(&o));
    for v in AGY_OVERRIDES {
        assert!(!out(&o).contains(&format!("{v}=")), "{v} reached the CLI");
        assert!(err(&o).contains(v), "no warning about {v}: {}", err(&o));
    }
    assert!(!err(&o).contains("stray-value"), "never shows the value");
}

#[test]
fn a_new_group_only_includes_the_agents_you_have() {
    let m = Machine::new();
    fs::remove_file(m.path("bin/agy")).unwrap();
    m.ok(&["new", "work"]);
    assert!(m.shim("claude-work").exists() && m.shim("codex-work").exists());
    assert!(!m.shim("agy-work").exists());
    assert!(!m.path("home/.accenv/accounts/agy").exists());
    // An agent no group uses is not a problem; one that a group uses is.
    let o = m.accenv(&["doctor"]);
    assert!(o.status.success(), "{}{}", out(&o), err(&o));
    m.ok(&["account", "add", "agy", "work"]);
    m.ok(&["set", "work", "agy=work"]);
    assert!(!m.accenv(&["doctor"]).status.success());
    // With none installed there is nothing to put in the group.
    fs::remove_file(m.path("bin/claude")).unwrap();
    fs::remove_file(m.path("bin/codex")).unwrap();
    assert!(!m.accenv(&["new", "empty"]).status.success());
}

#[test]
fn an_agent_started_by_its_absolute_path_from_another_stays_in_the_group() {
    let m = Machine::new();
    m.three_groups();
    m.ok(&["new", "only-claude", "codex=none"]);
    let real = m.path("bin/codex");
    let args = ["spawn", real.to_str().unwrap()];
    let codex = |shim: &str| {
        let mut c = m.launch(shim, &args, "repo");
        let o = c
            .env("CODEX_HOME", "/someone/else")
            .env("OPENAI_API_KEY", "for-my-project")
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", err(&o));
        out(&o).lines().last().unwrap().to_string()
    };
    let s = codex("claude-project-x");
    assert!(s.contains(&m.account("codex", "personal")), "{s}");
    // Keys of the other agents stay: commands Claude runs may need them.
    assert!(s.contains("key=for-my-project"), "{s}");
    let s = codex("claude-only-claude");
    assert!(s.contains("only-claude-has-no-codex-account"), "{s}");
}

#[test]
fn two_accenv_folders_on_path_never_call_each_other_forever() {
    let m = Machine::new();
    m.three_groups();
    let second = m.path("second");
    let o = m
        .process(accenv_bin(), &["new", "work"], "repo")
        .env("ACCENV_HOME", &second)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", err(&o));
    let path = format!(
        "{}:{}:{}:/usr/bin:/bin",
        m.path("home/.accenv/shims").display(),
        second.join("shims").display(),
        m.path("bin").display()
    );
    let mut child = m
        .launch("claude-work", &[], "repo")
        .env("PATH", path)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    // Each call replaces the previous one, so stopping this process stops the loop.
    let start = std::time::Instant::now();
    while child.try_wait().unwrap().is_none() {
        if start.elapsed().as_secs() >= 5 {
            child.kill().unwrap();
            panic!("the executables keep calling each other");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let s = out(&child.wait_with_output().unwrap());
    assert!(s.contains(&m.account("claude", "work")), "{s}");
}

#[test]
fn a_new_empty_account_says_what_it_does_not_have() {
    let m = Machine::new();
    let s = m.ok(&["new", "work"]);
    assert!(s.contains("sign in") && s.contains("skills"), "{s}");
    let s = m.ok(&["new", "same", "claude=work", "codex=work", "agy=work"]);
    assert!(!s.contains("sign in") && !s.contains("skills"), "{s}");
}

#[test]
fn status_asks_each_official_cli_which_login_it_has() {
    let m = Machine::new();
    // Like the real ones: Claude answers in JSON, the others with text; all exit 1 when
    // signed out. "Signed in" here means the account folder has a file called in.
    m.executable(
        "bin/claude",
        r#"#!/bin/sh
[ "$*" = "auth status" ] || exit 9
[ -n "$ANTHROPIC_API_KEY" ] && exit 9
[ -f "$CLAUDE_CONFIG_DIR/in" ] || { echo '{"loggedIn": false}'; exit 1; }
echo '{"loggedIn": true, "email": "me@example.com", "orgName": "Acme", "orgId": "1", "subscriptionType": "max", "secret": "TOKEN"}'
"#,
    );
    m.executable(
        "bin/codex",
        r#"#!/bin/sh
[ "$*" = "login status" ] || exit 9
[ -f "$CODEX_HOME/in" ] || { echo "Not logged in" >&2; exit 1; }
echo "Logged in using an API key - sk-proj-***SECRET" >&2
"#,
    );
    m.executable(
        "bin/agy",
        r#"#!/bin/sh
[ "$2 $3 $4" = "--no-server login --status" ] || exit 9
[ -f "${1#*=}/in" ] || { echo "Error: not signed in" >&2; exit 1; }
echo "Signed in"
"#,
    );
    m.ok(&["new", "work"]);
    m.ok(&["new", "personal"]);
    m.ok(&["new", "third", "claude=none", "codex=none"]);
    for a in ["claude/work", "claude/personal", "codex/work", "agy/work"] {
        fs::write(m.path("home/.accenv/accounts").join(a).join("in"), "").unwrap();
    }
    let o = m
        .process(accenv_bin(), &["status"], "repo")
        .env("ANTHROPIC_API_KEY", "stray")
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", err(&o));
    let s = out(&o);
    let line = |agent: &str, account: &str| {
        s.lines()
            .find(|l| l.split_whitespace().take(2).eq([agent, account]))
            .unwrap_or_else(|| panic!("no line for {agent} {account}: {s}"))
            .to_string()
    };
    let claude = line("claude", "work");
    for text in ["me@example.com", "Acme", "max"] {
        assert!(claude.contains(text), "{claude}");
    }
    assert!(line("codex", "work").contains("signed in"), "{s}");
    assert!(line("codex", "personal").contains("not signed in"), "{s}");
    assert!(line("agy", "work").contains("signed in"), "{s}");
    assert!(line("agy", "third").contains("not signed in"), "{s}");
    assert!(!s.contains("SECRET") && !s.contains("TOKEN"), "{s}");
    // Signing in twice with the same browser session is easy to do by mistake.
    assert!(s.contains("same login"), "{s}");
}

#[test]
fn with_the_shims_last_on_path_only_names_with_a_group_use_accenv() {
    let m = Machine::new();
    m.three_groups();
    m.ok(&["new", "only-claude", "codex=none", "agy=none"]);
    let shims = m.path("home/.accenv/shims");
    let path = format!(
        "{}:/usr/bin:/bin:{}",
        m.path("bin").display(),
        shims.display()
    );
    let run = |program: &Path, args: &[&str]| {
        let mut c = m.process(program, args, "repo");
        c.env("PATH", &path).output().unwrap()
    };
    let last = |o: Output| out(&o).lines().last().unwrap_or_default().to_string();
    // Whatever an agent starts by its plain name stays in the group.
    for agent in ["claude", "codex", "agy"] {
        let s = last(run(&m.shim("claude-project-x"), &["spawn", agent]));
        let account = if agent == "codex" {
            "personal"
        } else {
            "project-x"
        };
        assert!(s.contains(&m.account(agent, account)), "{agent}: {s}");
    }
    let o = run(&m.shim("claude-only-claude"), &["spawn", "agy"]);
    assert!(!o.status.success(), "{}", out(&o));
    // Agents starting agents do not make PATH grow.
    let s = last(run(
        &m.shim("claude-work"),
        &["spawn", "codex", "spawn", "sh", "-c", "echo \"$PATH\""],
    ));
    let shims = shims.to_str().unwrap();
    assert!(s.starts_with(shims) && s.matches(shims).count() == 1, "{s}");
    // It is a valid setup, but it must be said, also when choosing a default.
    let o = run(accenv_bin(), &["doctor"]);
    assert!(o.status.success(), "{}{}", out(&o), err(&o));
    for args in [&["doctor"][..], &["use", "work"], &["local", "work"]] {
        let s = out(&run(accenv_bin(), args));
        assert!(s.contains("only names with a group"), "{args:?}: {s}");
    }
    // Not being on PATH at all is still a problem.
    let mut c = m.process(accenv_bin(), &["doctor"], "repo");
    let o = c.env("PATH", m.path("bin")).output().unwrap();
    assert!(!o.status.success(), "{}", out(&o));
}

/// Two Claude accounts that already have a conversation each, plus a login and settings.
fn two_used_accounts(m: &Machine) -> (PathBuf, PathBuf) {
    m.ok(&["new", "work"]);
    m.ok(&["new", "personal"]);
    let dir = |name: &str| m.path("home/.accenv/accounts/claude").join(name);
    for name in ["work", "personal"] {
        fs::create_dir_all(dir(name).join("projects/repo/memory")).unwrap();
        fs::write(dir(name).join("projects/repo/old.jsonl"), name).unwrap();
        fs::write(dir(name).join("settings.json"), name).unwrap();
        fs::write(dir(name).join(".credentials.json"), name).unwrap();
        fs::set_permissions(
            dir(name).join(".credentials.json"),
            fs::Permissions::from_mode(0o000),
        )
        .unwrap();
    }
    (dir("work"), dir("personal"))
}

#[test]
fn accounts_share_nothing_unless_asked() {
    let m = Machine::new();
    let (work, personal) = two_used_accounts(&m);
    fs::write(work.join("projects/repo/new.jsonl"), "x").unwrap();
    assert!(!personal.join("projects/repo/new.jsonl").exists());
    assert!(!personal.join("projects").is_symlink());
    assert!(!m.ok(&["account", "ls"]).contains("shares"));
}

#[test]
fn shared_accounts_see_the_same_conversations_and_memory_but_keep_their_own_login() {
    let m = Machine::new();
    let (work, personal) = two_used_accounts(&m);
    let text = m.ok(&["share", "claude", "personal", "work"]);
    assert!(text.contains("projects.before-sharing"), "{text}");

    fs::write(personal.join("projects/repo/new.jsonl"), "from personal").unwrap();
    fs::write(work.join("projects/repo/memory/MEMORY.md"), "from work").unwrap();
    let read = |p: PathBuf| fs::read_to_string(p).unwrap();
    assert_eq!(read(work.join("projects/repo/new.jsonl")), "from personal");
    assert_eq!(
        read(personal.join("projects/repo/memory/MEMORY.md")),
        "from work"
    );
    // Undoing file changes needs this folder. Created here, because neither account had it.
    fs::write(work.join("file-history/a"), "x").unwrap();
    assert!(personal.join("file-history/a").exists());

    for (dir, name) in [(&work, "work"), (&personal, "personal")] {
        assert_eq!(read(dir.join("settings.json")), name);
        assert!(!dir.join("settings.json").is_symlink());
        assert!(!dir.join(".credentials.json").is_symlink());
        let started = out(&m
            .launch(&format!("claude-{name}"), &[], "repo")
            .output()
            .unwrap());
        assert!(started.contains(&m.account("claude", name)), "{started}");
    }
    assert!(m
        .ok(&["account", "ls"])
        .contains("shares conversations with work"));
    m.ok(&["doctor"]);
    // Asking again changes nothing.
    m.ok(&["share", "claude", "personal", "work"]);
    assert_eq!(
        read(personal.join("projects.before-sharing/repo/old.jsonl")),
        "personal"
    );
}

#[test]
fn unsharing_gives_each_account_its_own_conversations_back() {
    let m = Machine::new();
    let (work, personal) = two_used_accounts(&m);
    m.ok(&["share", "claude", "personal", "work"]);
    fs::write(personal.join("projects/repo/new.jsonl"), "x").unwrap();
    m.ok(&["unshare", "claude", "personal"]);

    assert!(!personal.join("projects").is_symlink());
    assert!(!personal.join("projects.before-sharing").exists());
    let old = |d: &Path| fs::read_to_string(d.join("projects/repo/old.jsonl")).unwrap();
    assert_eq!(old(&personal), "personal");
    assert_eq!(old(&work), "work");
    assert!(work.join("projects/repo/new.jsonl").exists());
    assert!(!personal.join("projects/repo/new.jsonl").exists());
    m.ok(&["doctor"]);
    assert!(!m
        .accenv(&["unshare", "claude", "personal"])
        .status
        .success());
}

#[test]
fn sharing_refuses_anything_unclear_and_changes_nothing() {
    let m = Machine::new();
    let (_, personal) = two_used_accounts(&m);
    let refused = |args: &[&str], why: &str| {
        let o = m.accenv(args);
        assert!(!o.status.success(), "{args:?}");
        assert!(err(&o).contains(why), "{args:?}: {}", err(&o));
        assert!(!personal.join("projects").is_symlink(), "{args:?}");
    };
    refused(&["share", "claude", "personal", "personal"], "itself");
    refused(&["share", "claude", "personal", "nope"], "does not exist");
    refused(&["share", "codex", "personal", "work"], "only for claude");

    // A copy kept from before must never be overwritten, and nothing is left half done.
    fs::create_dir(personal.join("file-history")).unwrap();
    fs::create_dir(personal.join("file-history.before-sharing")).unwrap();
    refused(&["share", "claude", "personal", "work"], "already exists");
    assert!(personal.join("projects/repo/old.jsonl").exists());
}

#[test]
fn an_account_others_share_with_cannot_be_forgotten_or_chained() {
    let m = Machine::new();
    two_used_accounts(&m);
    m.ok(&["new", "third"]);
    m.ok(&["share", "claude", "personal", "work"]);
    for args in [
        &["share", "claude", "third", "personal"][..],
        &["share", "claude", "work", "third"],
        &["share", "claude", "personal", "third"],
    ] {
        assert!(!m.accenv(args).status.success(), "{args:?}");
    }
    m.ok(&["rm", "work"]);
    m.ok(&["rm", "personal"]);
    for name in ["work", "personal"] {
        let o = m.accenv(&["account", "rm", "claude", name]);
        assert!(err(&o).contains("accenv unshare claude personal"));
    }
    m.ok(&["unshare", "claude", "personal"]);
    m.ok(&["account", "rm", "claude", "work"]);
}

#[test]
fn sharing_waits_until_the_account_has_no_open_session() {
    let m = Machine::new();
    let (_, personal) = two_used_accounts(&m);
    m.executable("bin/claude-open", "#!/bin/sh\nsleep 30\n");
    let mut open = Command::new(m.path("bin/claude-open")).spawn().unwrap();
    fs::create_dir(personal.join("sessions")).unwrap();
    // Claude Code keeps one file per open session, named after its process.
    fs::write(personal.join(format!("sessions/{}.json", open.id())), "{}").unwrap();

    let o = m.accenv(&["share", "claude", "personal", "work"]);
    assert!(err(&o).contains("open"), "{}", err(&o));
    assert!(!personal.join("projects").is_symlink());
    open.kill().unwrap();
    open.wait().unwrap();
    m.ok(&["share", "claude", "personal", "work"]);
}

#[test]
fn doctor_notices_when_the_shared_folder_is_no_longer_shared() {
    let m = Machine::new();
    let (_, personal) = two_used_accounts(&m);
    m.ok(&["share", "claude", "personal", "work"]);
    fs::remove_file(personal.join("projects")).unwrap();
    fs::create_dir(personal.join("projects")).unwrap();
    let o = m.accenv(&["doctor"]);
    assert!(!o.status.success());
    assert!(out(&o).contains("no longer shared"), "{}", out(&o));
}

#[test]
fn output_cut_short_by_another_program_is_not_an_error() {
    let m = Machine::new();
    m.three_groups();
    // `accenv account ls | true`: nobody reads what it prints.
    let mut c = m.process(accenv_bin(), &["account", "ls"], "repo");
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let o = c.stdout(writer).output().unwrap();
    assert!(!err(&o).contains("panicked"), "{}", err(&o));
}
