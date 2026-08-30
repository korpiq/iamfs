# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Rules

Before acting, scan `rules/` for files relevant to the current task. Directory and file names indicate when each rule applies. Rules take precedence over general intuition.

## Project Overview

`iamfs` is a FUSE-based virtual filesystem mounted at `/iam` that exposes Linux identity and access management resources as navigable files. Users, groups, and memberships are managed with standard shell primitives (`mkdir`, `rm`, `ln -s`, `echo`) instead of `useradd`/`gpasswd`/etc.

The Rust implementation does not exist yet. The existing documents and tests define what it must do.

## Key Documents

| Document | What it covers |
|---|---|
| `docs/iamfs-abstract.md` | VFS layout, permission model, operational mechanics, lifecycle semantics |
| `docs/iamfs-fuse-rust-design.md` | Rust structs, inode formula, FUSE callback logic, backend trait, config schema |
| `docs/iamfs-mock-spec.md` | Mock backend dataset schema and `IdentityBackend` trait implementation for testing |
| `test/iamfs-read-only-tests.bats` | Black-box acceptance tests for read-only mode |

Read the relevant document rather than relying on this file for architectural details.

## Build & Test

The Rust implementation does not exist yet. When created, it will be a standard Cargo workspace.

```bash
cargo build --release
cargo test
```

BATS acceptance tests (requires `bats`, `fusermount`, and a running `iamfs` binary):

```bash
export SUT_BIN="./target/release/iamfs"
export TEST_CONF="/etc/iamfs/iamfs.conf"
bats test/iamfs-read-only-tests.bats
```