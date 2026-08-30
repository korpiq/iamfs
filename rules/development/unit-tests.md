# Rule: Unit Tests as Executable Documentation

**When to apply:** When adding or modifying any non-trivial function.

Every non-trivial function should have at least one `#[cfg(test)]` unit test that documents its expected behaviour as code. The test name should read as a plain-English description of what the function does or guarantees (e.g. `user_dir_uid_round_trips`, `static_attr_returns_none_for_unknown_inode`).

This is not strictly TDD — the test may be written after the function — but it must exist before the commit is made. Trivial one-liners (getters, delegating wrappers) may be skipped at the author's discretion.

Tests should cover the normal case and at least one boundary or rejection case where the function could plausibly misbehave.
