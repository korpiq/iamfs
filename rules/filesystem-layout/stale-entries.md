# Rule: Representing Stale / Unmappable Group Members

**When to apply:** When loading group data from any backend and a member username cannot be resolved to an active UID.

Stale members are exposed as dangling symlinks inside `members/` pointing to `../../../../users/by-id/-999999999`.

The sentinel value `-999999999` is chosen because:
- It is never a valid POSIX UID (POSIX reserves `-1` cast to `uid_t`; -999999999 is outside the valid range)
- It avoids collision with real accounts (unlike `65534` / `nobody`)
- The target path is guaranteed not to exist, keeping the symlink permanently dangling

VFS behavior for a stale symlink:
- `lstat()` / `readdir()` on `members/` succeeds and shows the entry as a symlink
- `stat()` or traversal through the symlink returns `ENOENT`
- `rm members/<username>` is allowed and triggers backend removal of the stale entry

Source: `docs/iamfs-abstract.md` §4 "Handling Stale/Orphaned Group Members".