# Rule: Conventional Commit Messages with Scope

**When to apply:** Every time a commit is created.

All commit messages must follow the Conventional Commits format with a mandatory scope:

```
type(scope): short description
```

Common types: `feat`, `fix`, `refactor`, `test`, `docs`, `chore`, `build`.

The scope identifies the part of the project being changed. Examples for this project: `vfs`, `fuse`, `config`, `backend`, `rules`, `docs`, `test`, `build`.

Keep the description lowercase and imperative ("add", "fix", "remove" — not "added" or "fixes").
