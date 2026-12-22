# Using accenv with Orca

[Orca](https://github.com/stablyai/orca) manages accounts too: it starts Claude Code, Codex and Antigravity with the account chosen in its settings. Both can live together if each one has its own commands:

| You use | Who chooses the account |
|---|---|
| Orca's chats, new-agent tab and `orca agent launch` | Orca |
| `claude`, `codex` or `agy` in a terminal | Orca inside Orca, your usual login outside |
| `claude-work`, `codex-personal`, ... in any terminal | accenv |
| An agent started from `claude-work` | accenv, same group |

## Set it up

Put the accenv folder last on `PATH`, and first only inside a group. At the end of `~/.zshrc`:

```sh
path=(${path:#$HOME/.accenv/shims})
if [[ -n $AGENT_PROFILE ]]; then path=($HOME/.accenv/shims $path); else path+=($HOME/.accenv/shims); fi
```

Open a new terminal and run `accenv doctor`. It should say that only names with a group use accenv. That is the point of this setup, and the reason why `accenv use` and `accenv local` do not change the plain names in it.

## Open a session with a group

In an Orca terminal, type `claude-personal`. From a script or another agent:

```sh
orca terminal create --worktree path:/path/to/project --title "Claude personal" --command "$HOME/.accenv/shims/claude-personal"
```

Orca recognizes the agent in that tab as usual. The first time in a folder, Claude Code asks whether you trust it.

To let your agents do this, give them the [accenv skill](../skills/accenv/SKILL.md). Then you can ask: *"open an Orca session with my personal Claude, using accenv"*.

## Problems

- **`--gemini_dir would move agy to another account` in an Antigravity chat.** The accenv folder comes first on `PATH`, so the chat reaches accenv instead of the official `agy`. Use the setup above and restart Orca if it still remembers the old order.
- **Codex opens another account.** Plain `codex` in Orca follows Orca's choice. Use `codex-<group>` to choose it yourself.
- **A paired computer.** accenv has to be installed there, with its own groups and logins. Nothing is synced.

Tried with Orca on Linux and macOS in December 2026. Other apps that start agents by their plain name should work with the same setup, but have not been tried.
