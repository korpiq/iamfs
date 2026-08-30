# Rule: Strict Symlink Target Validation in members/

**When to apply:** When implementing the `symlink` FUSE callback for paths inside `groups/by-id/<gid>/members/`.

The incoming symlink target string must match exactly one of two allowed patterns:

1. **Sentinel target:** `../../../../users/by-id/-999999999`
2. **Valid user target:** `../../../../users/by-id/<uid>` where `<uid>` is the actual UID of the user whose name matches the symlink filename.

Any other target — absolute paths, paths to other directories, or a UID that does not match the username — must cause the call to return `EINVAL` immediately without touching backend state.

Validation steps for pattern 2:
- Confirm the target string has the exact relative prefix `../../../../users/by-id/`
- Look up the username (symlink name) to get its UID
- Confirm the UID in the target string matches

Source: `docs/iamfs-abstract.md` §4 "Strict Symlink Target Validation Rules".