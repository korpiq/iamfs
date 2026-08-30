# Identity and Access Management Filesystem for Linux

IAMFS is a FUSE-based virtual filesystem mounted at `/iam` that exposes Linux identity and access management (IAM) resources as navigable files. Users, groups, and memberships are managed with standard shell primitives (`mkdir`, `rm`, `ln -s`, `echo`) instead of `useradd`/`gpasswd`/etc.

## Prerequisites

| Requirement | Notes |
|---|---|
| Rust 1.85+ | Install via [rustup](https://rustup.rs) |
| `libfuse3-dev` | Debian/Ubuntu: `sudo apt install libfuse3-dev`; Fedora: `sudo dnf install fuse3-devel` |
| `fusermount3` | Comes with `fuse3` package |
| `bats` | For acceptance tests: `sudo apt install bats` or `brew install bats-core` |

## Installation

```bash
./install.sh
```

This builds the release binary, installs it to `/usr/local/bin/iamfs`, enables `user_allow_other` in `/etc/fuse.conf` (required for non-root mounts with `-o allow_other`), and creates the `/iam` mount point.

## Mounting

```bash
iamfs -o allow_other,ro /iam
```

Unmount with:

```bash
fusermount -u /iam
```

## Rules

Project rules are kept in `rules/`. Before taking any action, check whether any file under `rules/` applies to what you are about to do — directory and file names indicate when each rule should be followed.

## Key Documents

| Document | What it covers |
|---|---|
| `docs/iamfs-abstract.md` | VFS layout, permission model, operational mechanics, lifecycle semantics |
| `docs/iamfs-fuse-rust-design.md` | Rust structs, inode formula, FUSE callback logic, backend trait, config schema |
| `docs/iamfs-mock-spec.md` | Mock backend dataset schema and `IdentityBackend` trait implementation for testing |
| `tests/acceptance/iamfs-read-only-tests.bats` | Black-box acceptance tests for read-only mode |

## Testing

```bash
./test.sh
```

This builds the project, runs Rust unit tests, and runs the BATS acceptance suite. The acceptance tests require `bats` and `user_allow_other` enabled in `/etc/fuse.conf` (done by `install.sh`).
