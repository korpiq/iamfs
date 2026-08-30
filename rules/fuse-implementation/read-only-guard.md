# Rule: Read-Only Mode Guard in Mutating Callbacks

**When to apply:** When implementing any FUSE callback that mutates filesystem state.

Affected callbacks: `mkdir`, `create`, `write`, `symlink`, `unlink`, `rmdir`, `rename`, `setattr`.

The very first action in each of these callbacks must be a pre-flight check against `config.read_only`. If true, return `EROFS` immediately without acquiring any write locks or calling any backend.

```rust
if self.state.read().unwrap().config.read_only {
    reply.error(libc::EROFS);
    return;
}
```

This enforces the minimal read-only operational mode defined in `docs/iamfs-abstract.md` §4 and specified in `docs/iamfs-fuse-rust-design.md` §5.1.