# Rule: by-name/ Directories Are Strictly Read-Only

**When to apply:** When implementing any VFS operation targeting a path under `users/by-name/` or `groups/by-name/`.

Symlinks inside `by-name/` are populated, renamed, and removed automatically by the daemon in response to backend events. They must never be directly manipulated by an external caller.

Any `symlink`, `unlink`, `rename`, or directory-mutating call targeting a `by-name/` path must return `EROFS` or `EPERM` immediately.

All account mutations (create, rename, delete) must go through the corresponding `by-id/<id>/` path. The `by-name/` entry updates as a side-effect.

Source: `docs/iamfs-abstract.md` §4 "Read-Only Virtual Name-To-ID Mappings".