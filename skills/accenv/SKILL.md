---
name: accenv
description: Start Claude Code, Codex or Antigravity (agy) with a chosen account through accenv. Use when the user asks to open, launch or delegate to one of these agents with a given account or group ("with my personal Claude", "using accenv", "claude-work"), asks which account an agent would use, or gets an error that starts with "accenv:".
---

# accenv

accenv groups say which account each agent uses. Every agent and group has its own executable, `<agent>-<group>`: `claude-work`, `codex-personal`, `agy-personal`. They are in `~/.accenv/shims` and take the same arguments as the official CLI.

## Rules

1. **Never use an account the user did not choose.** If the group is not clear, run `accenv ls` and ask.
2. **If accenv fails, stop and show the error.** Do not retry with another group, the plain command or the CLI's absolute path.
3. **Never open credential files** (`.credentials.json`, `auth.json` and similar) or the system keyring. The commands below are enough.
4. **Ask before** signing in or out, before `accenv new`, `set`, `rm`, `use`, `local`, `account`, `share` or `unshare`, and before editing the user's shell files.

## Start an agent

Check the account, then start it by its full path, which works even if the folder is not on `PATH`:

```sh
accenv ls                                       # groups and their executables
accenv status                                   # which login each account has
~/.accenv/shims/claude-personal                 # interactive
~/.accenv/shims/claude-personal -p "..."        # one answer, no interface
~/.accenv/shims/codex-work exec "..."
~/.accenv/shims/agy-personal -p "..."
accenv exec work -- ./my-script.sh              # any program, with the whole group
```

If `accenv` is not found, try `~/.cargo/bin/accenv`. `accenv status` shows the email only for Claude. For Antigravity use `agy-<group> login --status`. For Codex only the user can see it, with `/status` inside `codex-<group>`.

An agent started this way passes its group on: inside `claude-work`, `~/.accenv/shims/codex` uses the Codex account of `work`. To stay in your own group, do not name another one. `$AGENT_PROFILE` holds the current group.

Accounts have separate conversations unless `accenv account ls` says one shares with another. Only then can `claude-<group> -c` continue what the other account was doing in the same folder. Suggest `accenv share` if the user wants that, but never run it on your own: it lets one account read the other's conversations. If Claude refuses because the session belongs to another login, stop and tell the user: never add `--allow-account-switch` on your own.

## In an Orca terminal

`orca agent launch`, `orca worktree create --agent` and Orca's chats use the account chosen in Orca, not accenv. To use a group, open a terminal with its executable:

```sh
orca terminal create --worktree path:/path/to/project --title "Claude personal" --command "$HOME/.accenv/shims/claude-personal"
```

If Claude asks whether to trust the folder, leave that answer to the user. More: https://github.com/alerodrom/accenv/blob/main/docs/orca.md

## Errors

| Message | What to do |
|---|---|
| `no group applies here` | Ask which group, then use `<agent>-<group>` |
| `group 'x' has no codex account` | The user left that agent out. Tell them, don't add it yourself |
| `--gemini_dir would move agy to another account` | An app chose its own folder. See the Orca guide above |
| `ignoring ANTHROPIC_API_KEY ...` | Only a warning: the account's own login is used |
| The CLI says it is not signed in | Ask the user to sign in with that same executable |
| Anything about missing or old executables | Run `accenv doctor` and show the result |
