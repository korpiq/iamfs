# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project Overview

`iamfs` is a FUSE-based virtual filesystem that exposes Linux identity and access management (IAM) resources as a navigable file hierarchy mounted at `/iam`. The core philosophy is "everything is a file": users, groups, and memberships are managed with standard shell primitives (`mkdir`, `rm`, `ln -s`, `echo`) instead of `useradd`/`gpasswd`/etc.

The project is currently at **Step 3 of 4** in its development roadmap:
- **Step 1 (Done):** Abstract design — `docs/iamfs-abstract.md`
- **Step 2 (Done):** FUSE Rust implementation design — `docs/iamfs-fuse-rust-design.md`
- **Step 3 (Done):** Executable specification with mock backend and BATS tests — `docs/iamfs-mock-spec.md`, `test/iamfs-read-only-tests.bats`
- **Step 4 (Not started):** Production Rust FUSE driver

## Build & Test

The Rust implementation does not exist yet. When created, it will be a standard Cargo workspace.

```bash
cargo build --release          # Build the FUSE daemon
cargo test                     # Unit tests
```

BATS acceptance tests (black-box, filesystem-level):
```bash
# Requires: bats, fusermount, a running iamfs binary
export SUT_BIN="./target/release/iamfs"
export TEST_CONF="/etc/iamfs/iamfs.conf"
bats test/iamfs-read-only-tests.bats
```

The BATS suite mounts iamfs with `-o ro` against a mock backend and tests VFS behavior without root or real `/etc/passwd` modifications.

## Architecture

### Filesystem Layout

```
/iam/
├── users/
│   ├── yaml                    # Bulk read / batch upsert (regular file, not socket)
│   ├── by-id/<uid>/
│   │   ├── username, uid, shell, yaml
│   │   ├── home -> /home/<user>   (symlink)
│   │   ├── gecos/              # full_name, room_number, office_phone, home_phone
│   │   └── processes/<pid> -> /proc/<pid>
│   └── by-name/<user> -> ../by-id/<uid>   (read-only virtual view)
├── groups/
│   ├── yaml
│   ├── by-id/<gid>/
│   │   ├── name, gid, yaml
│   │   └── members/<username> -> ../../../../users/by-id/<uid>
│   └── by-name/<group> -> ../by-id/<gid>  (read-only virtual view)
└── mac/                        # Reserved, unimplemented
```

### Key Design Rules

**`by-name/` symlinks are strictly read-only** — managed automatically by the daemon, any direct write returns `EROFS`.

**Stale group members** are represented as dangling symlinks to `../../../../users/by-id/-999999999` (sentinel UID, guaranteed never to exist).

**Symlink target validation** in `members/`: only the sentinel path or `../../../../users/by-id/<uid>` where `<uid>` matches the symlink filename's actual UID are accepted; anything else returns `EINVAL`.

**Read-only mode**: all mutating FUSE callbacks (`mkdir`, `write`, `symlink`, `unlink`, `rmdir`) check `config.read_only` first and return `EROFS` immediately.

### Account Lifecycle State Machine

`Stub` (mkdir) → `Active` (write username) → `StaleMarker` (rm username) → `[Purged]` (rmdir or rm uid)

- `rm username` triggers `userdel`, tears down all property files, leaves ID dir + uid file as stale marker
- `rm shell` (or other simple field) empties the field via `usermod`, keeps the file node visible
- `rmdir gecos/` atomically clears all GECOS fields, directory stays
- `rmdir <uid>/` or `rm <uid>/uid` purges the stale marker from memory

### Rust Implementation

- **Crate:** `fuser` (FUSE bindings), `serde`/`serde_yaml` (config + mock data), `libc`
- **Concurrency:** `Arc<RwLock<IamFsState>>` for global tables; `Arc<Mutex<UserNode>>` for per-node writes
- **Inodes:** 64-bit, bitfield-partitioned: bit 63 = process flag, bit 62 = group class, bits 60–32 = UID/GID, bits 31–0 = sub-ID. Static inodes 1–10 are assigned to root dirs and yaml files.
- **Group member sub-IDs:** FNV-1a 31-bit hash of username with MSB set (`| 0x80000000`)
- **Backend trait:** `IdentityBackend` — `LocalShadowBackend` (shadow-utils), `SssdBackend`, `DirectLdapBackend`, `MockBackend`
- **Process spawning:** `std::process::Command` with `env_clear()` — no `system()`, no shell injection risk

### Configuration

Config file: `/etc/iamfs/iamfs.conf` (YAML). Key flags:
- `backend.engine`: `"local"` | `"sssd"` | `"ldap"` | `"mock"`
- `isolation.user_dir_owner_only_readable`: `true` → user dirs are `0500`, files are `0400`
- `isolation.group_dir_self_group_readable`: `true` → group dirs are `0550` (root:gid)
- `isolation.group_members_root_only_visible`: `true` → `members/` dir is `0500` (root:root)
- `read_only`: set via `-o ro` at mount time

Mount: `mount -t fuse.iamfs -o config=/etc/iamfs/iamfs.conf,allow_other,ro none /iam`

### Mock Backend for Testing

`MockBackend` loads `mock_data.yaml` (users: alice/1001, bob/1002; group: developers/2001 with stale_user → -999999999). All write methods return `EROFS`. This allows the full BATS suite to run unprivileged in containers.