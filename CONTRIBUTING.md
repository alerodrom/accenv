# Contributing

Thanks for having a look. Bug reports, ideas and pull requests are welcome, in English or Spanish. The code itself is in English.

## Reporting a problem

[Open an issue](https://github.com/alerodrom/accenv/issues/new/choose) with the command you ran and the message you got.

**Issues are public.** `accenv status` shows the email of each account, so hide it before pasting. Never post credential files, tokens or keys. If accenv used the wrong account or exposed a login, don't open an issue: follow [SECURITY.md](SECURITY.md).

## Sending a change

Small fixes can go straight to a pull request. For a new command or a change in how the account is chosen, open an issue first so we can agree on it before you spend time.

You need Rust 1.89 or newer. Before sending:

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

The tests use fake CLIs and a temporary home folder, so they never touch your accounts. You don't need Claude Code, Codex or Antigravity installed to run them.

What a change must respect, explained in [AGENTS.md](AGENTS.md):

- Never use an account other than the one chosen. When in doubt, fail with a clear error.
- Never read, copy, move or print credentials.
- A fix comes with a test that failed before it. Tests are not weakened to make them pass.

Using an AI agent is fine; `AGENTS.md` is written for it. Read and try what it wrote before sending it.

## Out of scope

Windows, a graphical interface, and changing account automatically when a usage limit runs out.
