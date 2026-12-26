<h1><img alt="accenv" src="docs/images/logo.svg" height="92"></h1>

**English** · [Español](README.es.md)

Account groups for AI coding agent CLIs (Claude Code, Codex and Antigravity). A group says which account each agent uses, and accenv turns it into real executables, such as `claude-work` or `codex-client-x`, that behave the same from your terminal, a script or an orchestrator. If accenv cannot tell which account you meant, it stops with an error instead of guessing.

![Three groups: work uses the work account in Claude Code and Codex; personal mixes personal Claude Code and Antigravity with the work Codex; client-x only has Claude Code](docs/images/groups.svg)

> Status: early. Tried by hand on Linux and macOS 26 (Apple silicon) with two signed-in accounts each of Claude Code 2.1.355, Codex 0.179.0 and Antigravity 1.6, running at the same time without mixing, and next to Orca. On macOS every login survived a reboot; several days of use are not checked yet. **Antigravity support is experimental**: it relies on options Google does not document. Windows is not supported.

## The problem it solves

You have several logins: a work Claude account, a personal one, a Codex account paid by a client. You want this folder to use work Claude with the client's Codex, and that folder to use personal Claude, and you want an agent that starts another agent to keep using the same set. Aliases fail as soon as a process that is not your interactive shell starts the CLI. Switching a global "active account" fails as soon as two terminals need different accounts at once.

accenv combines accounts from different agents into named groups and makes the choice per process, so `claude-work` and `claude-personal` can run side by side.

## Install

Put your system in the first line:

| | Intel/AMD | ARM |
|---|---|---|
| Linux | `x86_64-unknown-linux-musl` | `aarch64-unknown-linux-musl` |
| macOS | `x86_64-apple-darwin` | `aarch64-apple-darwin` (Apple silicon) |

```sh
target=x86_64-unknown-linux-musl
curl -fsSL "https://github.com/alerodrom/accenv/releases/latest/download/accenv-$target.tar.gz" | tar -xz
mkdir -p ~/.local/bin && mv "accenv-$target/accenv" ~/.local/bin/ && rm -r "accenv-$target"
accenv --version
```

If the last command is not found, add `~/.local/bin` to your `PATH`.

With Rust 1.89 or newer you can build it instead: `cargo install --git https://github.com/alerodrom/accenv --locked`.

**Check a download.** Each release has a `SHA256SUMS` file, and the [GitHub CLI](https://cli.github.com) can confirm that a file was built by this repository: `gh attestation verify accenv-<target>.tar.gz --repo alerodrom/accenv`.

**macOS.** The binaries are not notarized by Apple. If you download one with a browser, macOS may refuse to open it. Use the command above, or run `xattr -d com.apple.quarantine <path to accenv>` once you have checked the download.

## Quick example

```sh
echo 'export PATH="$HOME/.accenv/shims:$PATH"' >> ~/.zshrc   # at the end of the file

# Register logins you already have, in place. Nothing is moved or copied.
accenv account add claude work     --dir ~/.claude
accenv account add claude personal --dir ~/.claude-personal
accenv account add codex  work     --dir ~/.codex
accenv account add agy    work     --dir ~/.gemini   # Antigravity

# Groups. An installed agent you don't mention gets a new account named after the group.
accenv new work
accenv new personal codex=work        # personal Claude, but the work Codex login
accenv new client-x codex=none agy=none   # Claude only

claude-client-x                       # first run: log in once

accenv use work                       # default group everywhere
cd ~/src/x && accenv local client-x   # in this folder, `claude` uses client-x and `codex` refuses to start
accenv which claude                   # which account would run here, and why (--json)
accenv exec client-x -- my-orchestrator   # any program, with the group applied

accenv set client-x codex=work        # change a member (codex=none removes it)
accenv rm client-x                    # deletes the group, never the accounts
accenv status                         # which login each account has
accenv doctor                         # checks PATH, CLIs, account folders, executables
accenv regen                          # rewrites the executables, groups untouched
```

What it looks like, with invented accounts:

![accenv status lists the login of each account; codex refuses to start in a folder whose group has no Codex account; claude refuses to start when no group is chosen](docs/images/terminal.svg)

Shell completion:

```sh
accenv completions zsh  > ~/.zfunc/_accenv     # with fpath=(~/.zfunc $fpath) before compinit
accenv completions bash > ~/.local/share/bash-completion/completions/accenv
```

## How the account is chosen

For each launch, the first rule that applies wins:

1. The group in the command's name: `claude-personal`.
2. The `AGENT_PROFILE` environment variable.
3. The nearest `.agent-profile` file, walking up from the current folder.
4. The global default set with `accenv use`.

If no rule applies, the group does not exist, or the group has no account for that agent, the launch **fails** with a message that says how to fix it. accenv never falls back to some other account.

An agent and everything it starts stay in one group, whichever rule chose it: accenv passes `AGENT_PROFILE` on, so a Codex launched from that agent uses the same group even in another folder with its own `.agent-profile`. To change group on purpose, call it by name, such as `codex-personal`.

### Next to an app that manages accounts itself

With the shims first on `PATH`, plain `claude`, `codex` and `agy` go through accenv, also when an app such as Orca starts them. The app's own account choice is then ignored, and Orca's Antigravity chats fail, because they pass their own `--gemini-dir`. To leave the plain names to the app and use accenv only through names with a group (`claude-work`), put this at the end of `~/.zshrc` instead of the `export PATH` line:

```sh
path=(${path:#$HOME/.accenv/shims})
if [[ -n $AGENT_PROFILE ]]; then path=($HOME/.accenv/shims $path); else path+=($HOME/.accenv/shims); fi
```

Agents started from `claude-work` still stay in its group. Outside a group, `accenv use` and `.agent-profile` have no effect on the plain names; `accenv doctor` reminds you. [Using accenv with Orca](docs/orca.md) has the details, and how to open a session with a group from a script or another agent.

## For AI agents

[`skills/accenv/SKILL.md`](skills/accenv/SKILL.md) teaches an agent to start other agents with the right account, to stop when accenv refuses, and to leave credentials alone. It is a standard skill, so either of these works:

```sh
npx skills add alerodrom/accenv      # choose which agents get it
```

Or copy the `skills/accenv` folder into the skills folder of each account that needs it, such as `~/.claude/skills/`. Then ask for what you want: "open my personal Claude in this project, using accenv".

## What each account has of its own

An account folder holds more than the login: settings, skills, agents, commands, plugins, the personal `CLAUDE.md`/`AGENTS.md`, what the agent remembers about each project, and history. A skill installed in one account is not in the others, and a new account starts empty. accenv shares none of it unless you ask: settings can choose credentials, and memory can hold private work details. What works well without sharing:

- **Project knowledge and skills:** keep them in the repository (`AGENTS.md`, a `CLAUDE.md` that contains `@AGENTS.md`, `.claude/skills/`), so every agent and account sees them.
- **Your own preferences:** write a small file and import it from each account's personal `CLAUDE.md`.
- **Don't link whole account folders or settings files** to each other: one account could end up using another's credentials.

### Shared or separate: you choose

Accounts are separate by default. If you want two Claude accounts to work as one environment, turn it on:

```sh
accenv share claude personal work     # personal now uses work's conversations and memory
claude-personal -c                    # continue here what claude-work was doing
accenv unshare claude personal        # separate again
```

- **Shared:** conversations, what Claude remembers about each project, and the file copies that undo needs.
- **Never shared:** logins, settings, skills and plugins. Permissions you save in a project (`.claude/settings.json` and `.claude/settings.local.json`) already apply to every account.
- **Nothing is mixed or deleted.** What the first account had is set aside in `projects.before-sharing` and comes back when you stop. Conversations made while sharing stay with the second account.
- **Think before sharing work and personal accounts:** anything said in one can be read, and sent to the provider, from the other.
- **Claude asks before continuing with a different login.** If another email started the conversation, Claude Code 2.1.358 says so, because the other organization's admins may be able to read it. You choose whether to copy the conversation and continue. In scripts (`-p`) it stops unless you add `--allow-account-switch`. accenv never answers this for you.
- **Each switch between logins makes a copy.** The original stays as it was, so what you say later is only in the copy. Use `-c`, which opens the latest one in that folder.
- **The other login can't use Claude's earlier thinking,** only what was said and done, so its next answers may be slower and use more tokens. If the reasons matter, ask for a short summary before you switch.
- Close the account's open sessions first; accenv refuses otherwise. Don't use the same conversation from two accounts at once.
- Claude Code only for now. Switching is always your decision: accenv does not watch usage limits or change account by itself.

### From one agent to another

A conversation can't move from Claude to Codex or Antigravity, but a file can. Before you leave, ask: "write in `NOTES.md` what we decided, why, and what is left". Then tell the other agent: "read `NOTES.md` and continue". This needs no sharing, and only what is in the file reaches the other account.

Sharing also works in terminal managers: see [Using accenv with herdr](docs/herdr.md).

## Security

- **Credentials are never read, copied or moved.** accenv only tells the official CLI which folder to use (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`, or the `--gemini_dir` option for Antigravity) and then replaces itself with that CLI. A test checks that a credentials file with no read permission is never needed and never copied.
- **Variables that would override the login are removed** before the CLI starts, with a warning that names them but never shows their values (`ACCENV_QUIET=1` hides it). Commands the agent runs won't see them either. The list comes from tests with the real Claude Code and from the official docs ([Claude Code](https://code.claude.com/docs/en/authentication), [Codex](https://learn.chatgpt.com/docs/auth), [Antigravity](https://antigravity.google/docs/install)): API keys, auth and OAuth tokens, base URLs, custom headers, Anthropic profiles and workload identity, and the cloud provider switches. To keep one on purpose, add `keep_env = ["OPENAI_API_KEY"]` to that account in `~/.accenv/config.toml`.
- **`.agent-profile` holds only a group name**, so a cloned repository cannot inject arguments, paths or variables. Anything else in it is an error.
- **Groups point to accounts.** Deleting a group keeps its accounts, and forgetting an account keeps its folder.
- **Config changes are serialized.** Commands that change the configuration take a file lock, so two running at once cannot lose each other's changes.

To report a vulnerability, see [SECURITY.md](SECURITY.md).

## Limits

- A program that starts the official CLI by its absolute path bypasses the executables, unless an agent started by accenv launched it. Use `accenv exec`: it covers absolute paths too, and Claude Code or Codex cannot start with any account if the group leaves them out. Antigravity is the exception, see below.
- GUI apps usually don't read `~/.zshrc`. Give them the full path, for example `~/.accenv/shims/claude-work`.
- An app that manages accounts itself and sets `CLAUDE_CONFIG_DIR` or `CODEX_HOME` (Orca, for example) is overridden when it starts an agent through accenv: the group decides. See [Next to an app that manages accounts itself](#next-to-an-app-that-manages-accounts-itself). To keep using that app's login, register the folder it uses.
- A shell alias with the same name as an executable (for example an old `alias claude-personal=...`) hides it in interactive shells. Remove the alias or call `\claude-personal`.
- accenv controls the environment of the process, not the agents' settings files. Settings that choose credentials (for example `apiKeyHelper`, or an `env` block in a repository's `.claude/settings.json`) still apply.
- Claude Code keeps keyless Console logins and Anthropic profiles (`~/.config/anthropic`) outside its config folder, so those are not separated per account.
- Codex can store its login in the OS keyring instead of `auth.json` (`cli_auth_credentials_store`). Its [source code](https://github.com/openai/codex/blob/main/codex-rs/login/src/auth/storage.rs) gives each `CODEX_HOME` its own entry, so accounts stay separate, but moving the folder loses the login.
- Antigravity (`agy` 1.6 or newer) normally keeps one login in the system keyring, shared by every account. For each account other than the default `~/.gemini`, accenv starts it with `--gemini_dir` and makes it keep the login in a file inside the account's folder (`AGY_CLI_FORCE_FILE_TOKEN_STORAGE`), as it already does over SSH. Google documents neither switch, so an update could break this; an `agy` that no longer knows the option refuses to start.
- A program that starts `agy` by its absolute path cannot be told which folder to use, not even under `accenv exec`. There, accenv only keeps it away from the login in the keyring (unless the group uses the default account); it would still use a login file in `~/.gemini` if you have one. Start it as `agy`.
- Logins of Antigravity plugins (`~/.config/antigravity` or the keyring), its Remote Control service and its desktop app are not separated per account.
- Out of scope: Windows, a GUI, and rotating accounts when usage limits run out.

## Alternatives

Other tools solve related problems, several of them earlier and with more features. This comparison is based on each project's README as of 2026-12-21; check them for current details.

| Tool | How it picks the account | Groups accounts of different agents | Credential files |
|---|---|---|---|
| [aisw](https://github.com/burakdede/aisw) | A global active profile per agent; "contexts" switch several agents at once; optional guard that warns or blocks in a bound repository | Yes (contexts) | Writes the saved credentials where each agent reads them, after a backup |
| [ccdirenv](https://github.com/SuguruOoki/ccdirenv) | Shims; marker file, folder globs or the git remote's owner, then a default profile | One profile holds a Claude and a Codex folder | Leaves them in each profile's folder; `import` copies an existing folder |
| [claude-swap](https://github.com/realiti4/claude-swap) | Switches the stored login, by hand or automatically near a usage limit; `cswap run` starts one account in one terminal, optionally mapped to a folder | No, Claude only | Keeps its own copy of each account's login |
| [claude-code-account-switcher](https://github.com/Nemo-Illusionist/claude-code-account-switcher) | The folder you are in, through a shell hook and a wrapper for IDEs, then a default account | No, Claude only | One config folder per account; `import` adopts an existing one |
| [agys](https://github.com/Andiedie/agys) | `agys work` starts one profile per terminal, or a picker | No, Antigravity only | Each profile keeps its login in a file in its own folder, the same method accenv uses |
| [aiacc](https://github.com/CarlosDanielDev/aiacc) | One launcher per account, chosen by name (`claude-work`) | No | Points `CLAUDE_CONFIG_DIR`/`CODEX_HOME` at the account folder |
| [agenv](https://github.com/combinatrix-ai/agenv) | `agenv run` with global or per-project defaults; each profile has its own agent install | No, one agent per profile | Each profile has its own agent home |
| [caam](https://github.com/Dicklesworthstone/coding_agent_account_manager) | Backs up and restores auth files to switch instantly, aimed at rotating subscriptions when limits hit; also isolated profiles and project associations | Per tool | Copies auth files in and out of a vault |

Where accenv sits: it is not the first account switcher, and it does less than several of these (no git-owner detection, no automatic switching, no Gemini CLI, no Windows). What it offers is the combination of **groups that mix accounts from different agents and reuse one login in many groups**, **real executables per group that work for any process**, and **a strict rule that it never uses an account you didn't choose**: no fallback default, overriding variables removed, and no credential files touched.

## Uninstall

```sh
rm -rf ~/.accenv/shims ~/.accenv/config.toml ~/.accenv/.lock
rm ~/.local/bin/accenv        # or: cargo uninstall accenv. Then remove the PATH line from your shell's file
```

Folders you registered with `--dir` stay as they were. Accounts created by accenv, with their logins and history, are in `~/.accenv/accounts`: delete that folder only if you no longer want them.

## How this was built

The design, scope and acceptance criteria are mine. The implementation was written with AI coding agents, working against those acceptance tests: every behaviour above has a test in [`tests/acceptance.rs`](tests/acceptance.rs) that runs fake CLIs in a temporary `HOME`, never real accounts.

## Development

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Want to help? Start with [CONTRIBUTING.md](CONTRIBUTING.md). Rules for agents are in [AGENTS.md](AGENTS.md).

accenv is an independent project, not affiliated with Anthropic, OpenAI or Google.

## License

[MIT](LICENSE)
