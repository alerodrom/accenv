# Using accenv with herdr

[herdr](https://github.com/herdrdev/herdr) runs agents in terminal panes, so the commands accenv creates work in it as they are. Checked with herdr 0.9.5 and Claude Code 2.1.358 on Linux: two accounts side by side, both recognized by herdr as Claude, with their state.

## Change account without losing the conversation

Let the two accounts share conversations once (read [what that means](../README.md#shared-or-separate-you-choose) first):

```sh
accenv share claude personal work
```

Then, in the same pane, leave with `/exit` and continue with the other account:

```sh
claude-personal -c
```

If the two accounts have different logins, Claude first asks whether to continue a conversation the other one started.

`-c` continues the latest conversation in that folder, whichever of the two accounts it came from. To choose another one, use `claude-personal --resume`.

## After herdr restarts

If you install herdr's Claude integration, herdr can reopen conversations after its server restarts, and its documentation says it runs `claude --resume <id>`. That is the plain name, so **it may not be the account the pane had**. Turn it off in herdr's `config.toml` and reopen them yourself with the right name:

```toml
[session]
resume_agents_on_restore = false
```

This comes from [herdr's documentation](https://herdr.dev/docs/session-state/); it was not tried. Without the integration, herdr came back with empty shells and started no agent.
