# Changelog

## 0.1.0 (not released yet)

First version.

- Groups that say which Claude Code, Codex and Antigravity account to use, with one real executable per agent and group, such as `claude-work`.
- The group comes from the command's name, `AGENT_PROFILE`, the folder's `.agent-profile` or a global default. If none applies, it fails instead of guessing.
- An agent and everything it starts stay in the same group.
- Variables that would override an account's login are removed, with a warning.
- `accenv status` shows which login each account has, and `accenv doctor` checks the installation.

Read [Limits](https://github.com/alerodrom/accenv#limits) before relying on it. Linux and macOS only.
