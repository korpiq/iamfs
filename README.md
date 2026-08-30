# Identity and Access Management Filesystem for Linux

IAMFS is a FUSE-based virtual filesystem mounted at `/iam` that exposes Linux identity and access management (IAM) resources as navigable files. Users, groups, and memberships are managed with standard shell primitives (`mkdir`, `rm`, `ln -s`, `echo`) instead of `useradd`/`gpasswd`/etc.

The Rust implementation does not exist yet. The existing documents and tests define what it must do.

## Rules

Project rules are kept in `rules/`. Before taking any action, check whether any file under `rules/` applies to what you are about to do — directory and file names indicate when each rule should be followed.

## Key Documents

| Document | What it covers |
|---|---|
| `docs/iamfs-abstract.md` | VFS layout, permission model, operational mechanics, lifecycle semantics |
| `docs/iamfs-fuse-rust-design.md` | Rust structs, inode formula, FUSE callback logic, backend trait, config schema |
| `docs/iamfs-mock-spec.md` | Mock backend dataset schema and `IdentityBackend` trait implementation for testing |
| `tests/acceptance/iamfs-read-only-tests.bats` | Black-box acceptance tests for read-only mode |

## Build & Test

```bash
cargo build --release
cargo test
```

BATS acceptance tests (requires `bats`, `fusermount`, and a running `iamfs` binary):

```bash
export SUT_BIN="./target/release/iamfs"
export TEST_CONF="/etc/iamfs/iamfs.conf"
bats tests/acceptance/iamfs-read-only-tests.bats
```
