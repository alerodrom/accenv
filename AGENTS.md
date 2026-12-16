# Rules for agents working on accenv

These rules come from the project owner. They are not negotiable.

1. **Never use an account other than the one chosen.** When in doubt, fail with a clear error.
2. **Never read, copy, move or print credentials.** Do not open `.credentials.json`, `auth.json` or similar files, not even in tests or while debugging.
3. **Groups point to accounts** and are created or deleted whenever the user wants. Deleting a group never deletes an account or its folder.
4. **`.agent-profile` contains only a group name.** Nothing else is ever read from it.
5. **Tests use fake CLIs and a temporary HOME**, never the real accounts of whoever runs them.
6. **Never weaken or delete a test to make it pass.** Write a failing test first, then fix the code.
7. **Everything in the code is in English**: identifiers, comments, messages, test names and test data. `README.es.md` is the only Spanish file.

## Ask the owner first

- Creating the GitHub repository, pushing, or making it public.
- Publishing to crates.io or creating a release.
- Touching `~/.zshrc`, `~/.claude*`, `~/.codex`, or installing accenv on the owner's machine.

## Before you finish

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Out of scope: Antigravity, Windows, GUI, rotating accounts when limits run out.
