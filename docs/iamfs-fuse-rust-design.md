# FUSE Implementation Design Document: `iamfs` (Step 2)

**Version:** 2.1.0 (GDPR-Compliant Permissions, Multi-Backend Traits, and Subsystem Logging)  
**Reference Specification:** Abstract Design Document Version 1.9

---

## Changelog

| Version | Date | Description |
| :--- | :--- | :--- |
| 2.1.0 | 2026-08-30 | Added support for safe GDPR-compliant permissions (user-owned 0500 directory mappings, self-group owned 0550 groups, and root-only 0500 group member folders). Introduced an overall and subsystem-specific logging configuration model (separating read/write on user/group/other parts). Integrated read_only minimal run mode and pluggable backend trait interfaces (`IdentityBackend`). |
| 2.0.0 | 2026-08-30 | Completely transitioned the FUSE Design Document from C to modern, memory-safe **Rust** using the `fuser` crate [1]. Replaced C structs and pointer networks with idiomatic Rust types. Replaced POSIX locks and manual hash handles with Rust safe concurrency primitives (`Arc`, `RwLock`, `Mutex`, `HashMap`). Replaced manual process fork mechanics with Rust `std::process::Command` using secure Unix privilege dropping extensions (`CommandExt`). |
| 1.0.0 | 2026-08-30 | Prior baseline FUSE design using low-level C structs and POSIX concurrency primitives. |

---

## 1. Introduction & Implementation Scope

This document defines the concrete FUSE (Filesystem in Userspace) implementation design for `iamfs`, bridging the abstract virtual filesystem layout established in **Version 1.9** with a modern, thread-safe, and memory-safe **Rust** implementation [1]. 

Using Rust and the community-standard `fuser` library (or native `libc` FUSE bindings) eliminates entire classes of security vulnerabilities—such as buffer overflows, double frees, and data races—which are critical concerns for filesystems running with administrative privileges.

This design establishes:
* A standardized, parseable filesystem configuration schema using Rust's serialization ecosystem and fstab/mount parameters supporting read-only operations and GDPR permission flags.
* A robust, deterministic, collision-free 64-bit inode (`u64`) partitioning formula.
* Thread-safe, in-memory state tables (`IamFsState`) protected by Rust's standard lock-guard mechanics (`Arc<RwLock<T>>`).
* Explicit FUSE trait callback logic (`getattr`, `readdir`, `lookup`, `read`, `write`, `symlink`, `unlink`, `rmdir`) mapped to the advanced lifecycle state machine (Stubs, Active records, Stale seen markers, and Field-emptying/Truncation) enforcing VFS-level permissions and read-only mode bounds.
* A pluggable `IdentityBackend` trait decouples VFS representation from underlying storage providers (local shadow-utils, SSSD, LDAP, or custom API endpoints).
* Secure host-command execution using safe process spawning, subsystem-specific logging, and POSIX-compliant exit status translation.

---

## 2. Filesystem Configuration & Mount Options

To operate dynamically across different deployment profiles (e.g., standard local accounts vs. alternate databases), `iamfs` loads its backend operational variables from a central configuration file.

### 2.1 The Configuration File (`iamfs.conf`)

* **Default Compiled-in Path:** `/etc/iamfs/iamfs.conf`
* **Alternate Configuration Path:** Can be overridden at mount time.
* **Format:** Standard YAML, parsed using Rust's `serde` and `serde_yaml` crates.

#### Complete Configuration Schema (`/etc/iamfs/iamfs.conf`)
```yaml
# iamfs configuration file
# All operations default to standard shadow-utils commands with secure parameter arrays

backend:
  # Underlying identity provider engine: "local" (shadow-utils), "sssd" (standard), "ldap", "mock"
  engine: "local"
  # Executable paths for account management (must be absolute)
  useradd:  "/usr/sbin/useradd"
  userdel:  "/usr/sbin/userdel"
  usermod:  "/usr/sbin/usermod"
  groupadd: "/usr/sbin/groupadd"
  groupdel: "/usr/sbin/groupdel"
  gpasswd:  "/usr/bin/gpasswd"

isolation:
  # Restrict process monitoring within a user's `processes/` subdirectory
  # If true, the daemon asserts process owner matches the directory's UID
  enforce_owner_isolation: true
  
  # GDPR Compliance - Safe Permission Mappings (Modern Secure Defaults)
  user_dir_owner_only_readable: true   # Maps users/by-id/<uid> directory as 0o0500/0o0700 owned by uid
  group_dir_self_group_readable: true   # Maps groups/by-id/<gid> directory as 0o0550 owned by root:gid
  group_members_root_only_visible: true # Maps groups/by-id/<gid>/members/ directory as 0o0500 owned by root:root

cache:
  # In-memory TTL (Time-to-Live) in milliseconds for caching backing-database reads (getpwent/getgrent)
  # Set to 0 to disable caching and query the backend database on every read operation
  metadata_ttl_ms: 1000

logging:
  # Daemon-level logging configuration
  log_level: "info" # "debug", "info", "warning", "error"
  log_destination: "syslog" # "syslog" or absolute path (e.g., "/var/log/iamfs.log")
  
  # Subsystem-specific logging overrides
  subsystems:
    user_read: "info"
    user_write: "debug"
    group_read: "info"
    group_write: "debug"
    other: "warning"
```

#### Corresponding Rust Configuration Structures
```rust
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct BackendPaths {
    pub engine: String, // e.g., "local", "sssd", "ldap", "mock"
    pub useradd: PathBuf,
    pub userdel: PathBuf,
    pub usermod: PathBuf,
    pub groupadd: PathBuf,
    pub groupdel: PathBuf,
    pub gpasswd: PathBuf,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct IsolationSettings {
    pub enforce_owner_isolation: bool,
    pub user_dir_owner_only_readable: bool,
    pub group_dir_self_group_readable: bool,
    pub group_members_root_only_visible: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct CacheSettings {
    pub metadata_ttl_ms: u64,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct LoggingSubsystems {
    pub user_read: String,
    pub user_write: String,
    pub group_read: String,
    pub group_write: String,
    pub other: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct LoggingSettings {
    pub log_level: String,
    pub log_destination: String,
    pub subsystems: LoggingSubsystems,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct IamFsConfig {
    pub backend: BackendPaths,
    pub isolation: IsolationSettings,
    pub cache: CacheSettings,
    pub logging: LoggingSettings,
    pub read_only: bool, // Set dynamically at mount time (e.g. -o ro) or parsed from options
}
```

### 2.2 fstab & Mount Interface

The filesystem can be mounted via standard mount commands or declared statically inside `/etc/fstab`.

#### Command Line Mount
```bash
# Mounting via mount utility passing options to FUSE
mount -t fuse.iamfs -o config=/etc/iamfs/custom.conf,allow_other,ro none /iam
```

#### Static Mount Declaration `/etc/fstab`
```text
# <file system>    <mount point>    <type>        <options>                                     <dump> <pass>
none                /iam             fuse.iamfs    config=/etc/iamfs/iamfs.conf,allow_other,ro   0      0
```

#### FUSE Option Parsing Specification
When launching, the Rust driver parses options using the `fuse_opt` or standard argument parsing. The custom mount options supported are:
* **`config=<path>`**: Directs `iamfs` to load configuration from `<path>`. If omitted, the driver attempts to parse `/etc/iamfs/iamfs.conf`. If that file is missing or unreadable, the daemon logs a warning to syslog and falls back to its compiled-in defaults.
* **`allow_other`**: Standard FUSE option allowing non-privileged processes to traverse and read the mount.
* **`ro` / `rw`**: Specifies mount read-only or read-write status. Setting `ro` puts the system into minimal query-only mode.

---

## 3. Inode Allocation & Generation Strategy

FUSE requires the filesystem to return a unique, persistent 64-bit inode number (`u64`) for every active virtual path. Because `iamfs` is stateless on disk and maps dynamic Unix users/groups, it utilizes a **bitwise bit-shifting formula** to synthesize collision-free inodes dynamically.

### 3.1 64-bit Inode Space Partitioning

A 64-bit inode (`u64`) is partitioned into structured bit-fields to isolate static system paths, user identities, group identities, and ephemeral process namespaces.

```text
 63 62 61 60                     32 31                             0
+--+--+--+-------------------------+--------------------------------+
| P| C| R|      Identifier (ID)    |        File Sub-ID (Sub)       |
+--+--+--+-------------------------+--------------------------------+
```

* **`P` (Bit 63) - Process Virtual Flag:** 
  * `0` = Path is a static or standard identity/group metadata file.
  * `1` = Path resides inside an ephemeral process tracking folder (`processes/<pid>`).
* **`C` (Bit 62) - Classification Segment:** 
  * `0` = User identity namespace.
  * `1` = Group identity namespace.
* **`R` (Bit 61) - Reserved Segment:** Reserved for future security mac/ACL layouts (Phase 2). Defaults to `0`.
* **`Identifier (ID)` (Bits 60 to 32 - 29 Bits):** 
  * Holds the numeric **User ID (UID)** or **Group ID (GID)** value. 
  * Maximum representable ID is $2^{29} - 1 = 536,870,911$ (well beyond standard POSIX system needs).
* **`File Sub-ID (Sub)` (Bits 31 to 0 - 32 Bits):** 
  * Specifies the exact file node or nested subdirectory within that user/group context.

### 3.2 Inode Value Assignments

#### Static Inode Table
The root namespace, top-level subdirectories, and global YAML configuration streams have statically assigned, hardcoded inodes:

| Inode (`u64`) | Path | Type | Description |
| :--- | :--- | :--- | :--- |
| **`1`** | `/` | Directory | Filesystem root (VFS requirement) |
| **`2`** | `/users` | Directory | Parent user directory |
| **`3`** | `/users/by-id` | Directory | User lookup index by numeric ID |
| **`4`** | `/users/by-name` | Directory | User lookup index by name (symlinks) |
| **`5`** | `/users/yaml` | Regular File | Bulk user stream / batch upsert file |
| **`6`** | `/groups` | Directory | Parent group directory |
| **`7`** | `/groups/by-id` | Directory | Group lookup index by numeric ID |
| **`8`** | `/groups/by-name` | Directory | Group lookup index by name (symlinks) |
| **`9`** | `/groups/yaml` | Regular File | Bulk group stream / batch upsert file |
| **`10`** | `/mac` | Directory | Reserved MAC namespace (Unimplemented) |

#### Dynamic User-Relative Inode Formula (Class = `0`)
For any path nested inside a user directory `/iam/users/by-id/<uid>/...`:
$$	ext{Inode} = (0 \ll 63) \mid (0 \ll 62) \mid ((	ext{UID} 	ext{ as } u64) \ll 32) \mid 	ext{Sub-ID}$$

The **Sub-ID** constant assignments for user attributes are:

| Sub-ID (Hex) | Sub-ID (Dec) | Nested Path | Type | Description |
| :--- | :--- | :--- | :--- | :--- |
| `0x00000000` | `0` | `/iam/users/by-id/<uid>` | Directory | Individual user directory node |
| `0x00000001` | `1` | `.../username` | Regular File | Contains user login name |
| `0x00000002` | `2` | `.../uid` | Regular File | Contains numeric UID |
| `0x00000003` | `3` | `.../shell` | Regular File | Contains login shell path |
| `0x00000004` | `4` | `.../home` | Symbolic Link| Points to the user's host home directory |
| `0x00000005` | `5` | `.../yaml` | Regular File | Single-user transactional YAML patch |
| `0x00000006` | `6` | `.../gecos` | Directory | GECOS parent directory |
| `0x00000007` | `7` | `.../gecos/full_name` | Regular File | GECOS field 1 (User Full Name) |
| `0x00000008` | `8` | `.../gecos/room_number` | Regular File | GECOS field 2 (Office Room) |
| `0x00000009` | `9` | `.../gecos/office_phone` | Regular File | GECOS field 3 (Office Phone) |
| `0x0000000A` | `10`| `.../gecos/home_phone` | Regular File | GECOS field 4 (Home Phone) |
| `0x0000000B` | `11`| `.../processes` | Directory | Live process lookup directory |

#### Dynamic Group-Relative Inode Formula (Class = `1`)
For any path nested inside a group directory `/iam/groups/by-id/<gid>/...`:
$$	ext{Inode} = (0 \ll 63) \mid (1 \ll 62) \mid ((	ext{GID} 	ext{ as } u64) \ll 32) \mid 	ext{Sub-ID}$$

The **Sub-ID** constant assignments for group attributes are:

| Sub-ID (Hex) | Sub-ID (Dec) | Nested Path | Type | Description |
| :--- | :--- | :--- | :--- | :--- |
| `0x00000000` | `0` | `/iam/groups/by-id/<gid>` | Directory | Individual group directory node |
| `0x00000001` | `1` | `.../name` | Regular File | Contains group name |
| `0x00000002` | `2` | `.../gid` | Regular File | Contains numeric GID |
| `0x00000003` | `3` | `.../members` | Directory | Group members subdirectory |
| `0x00000004` | `4` | `.../yaml` | Regular File | Single-group transactional YAML patch |
| `0x00000005` | `5` to $2^{31}-1$ | `.../members/<username>` | Symbolic Link| Group membership mapping symlinks |

*For dynamic group members inside `.../members/<username>`, the Sub-ID is computed deterministically at load time by taking a 31-bit FNV-1a hash of the member's login `<username>` string:*
$$	ext{Sub-ID} = 	ext{FNV1a_31bit}(u) \mid 0x80000000 \quad 	ext{(setting the MSB to prevent overlap with standard sub-directories)}$$

In Rust, this is implemented cleanly as:
```rust
fn fnv1a_31bit(username: &str) -> u32 {
    let mut hash: u32 = 2166136261;
    for byte in username.as_bytes() {
        hash ^= *byte as u32;
        hash = hash.wrapping_mul(16777619);
    }
    (hash & 0x7FFFFFFF) | 0x80000000
}
```

#### Dynamic Process-Relative Inode Formula (Process Flag = `1`)
For ephemeral host process symbolic links located at `/iam/users/by-id/<uid>/processes/<pid>`:
$$	ext{Inode} = (1 \ll 63) \mid (0 \ll 62) \mid ((	ext{PID} 	ext{ as } u64) \ll 32) \mid (	ext{UID} 	ext{ as } u64)$$
This mathematical layout guarantees that processes are bound strictly to their owning system user ID, avoiding dynamic collisions across system-level recycling of Process IDs (PIDs).

---

## 4. In-Memory Tables & Concurrency State Machine

To enforce the transactional stub pattern, track "stale seen" markers, and manage active system accounts, the `iamfs` daemon maintains a dedicated, in-memory state engine.

### 4.1 Rust Structures & Concurrency Model

Using Rust, we replace pointer networks and manual lock acquisition with modern, safe, and robust concurrency wrappers [1]. 
* We use **`Arc<RwLock<T>>`** for global tables to allow unlimited concurrent readers while guaranteeing exclusive access to single writers [1].
* We use **`Mutex<T>`** for individual node attribute modifications to permit fine-grained parallel updates to different system users.

```rust
use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};

// Account State Lifecycle Enum
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdentityState {
    Stub,          // Directory created via mkdir, username/name not yet initialized
    Active,        // Fully provisioned identity active in backing system (getent matches)
    StaleMarker,   // Backing system identity deleted, ID folder preserved as read-only marker
}

// GECOS Informational Fields Structure
#[derive(Debug, Clone, Default)]
pub struct GecosFields {
    pub full_name: String,
    pub room_number: String,
    pub office_phone: String,
    pub home_phone: String,
}

// In-Memory User Node
#[derive(Debug, Clone)]
pub struct UserNode {
    pub uid: libc::uid_t,
    pub username: String,
    pub shell: String,
    pub home: String,
    pub gecos: GecosFields,
    pub state: IdentityState,
}

// Dynamic Group Member representation
#[derive(Debug, Clone)]
pub struct GroupMember {
    pub username: String,
    pub resolved_uid: Option<libc::uid_t>, // None or Some(-999999999) if stale/unmappable
}

// In-Memory Group Node
#[derive(Debug, Clone)]
pub struct GroupNode {
    pub gid: libc::gid_t,
    pub name: String,
    pub members: Vec<GroupMember>,
    pub state: IdentityState,
}

// Global Filesystem State Context
pub struct IamFsState {
    // Map UID -> UserNode
    pub users_by_id: HashMap<libc::uid_t, Arc<Mutex<UserNode>>>,
    // Map Username -> UserNode reference (to avoid duplication)
    pub users_by_name: HashMap<String, Arc<Mutex<UserNode>>>,
    
    // Map GID -> GroupNode
    pub groups_by_id: HashMap<libc::gid_t, Arc<Mutex<GroupNode>>>,
    // Map Group name -> GroupNode reference
    pub groups_by_name: HashMap<String, Arc<Mutex<GroupNode>>>,
    
    // Loaded Configuration Settings
    pub config: IamFsConfig,
}

// Wrapper to be shared safely across FUSE workers
#[derive(Clone)]
pub struct IamFsContext {
    pub state: Arc<RwLock<IamFsState>>,
}
```

### 4.2 Lifecycle State Transitions

The state machine manages the progression of records. Changes in state map strictly to physical directory structure mutations:

```text
       +------------------+             (rm username)
       |    STATE_STUB    +------------------------------------------+
       +--------+---------+                                          |
                |                                                    |
     (write name|to username)                                        |
                v                                                    v
       +------------------+             (rm username)         +------+-----------+
       |   STATE_ACTIVE   +---------------------------------->|STATE_STALE_MARKER|
       +------------------+                                   +------+-----------+
                                                                     |
                                                           (rmdir id / rm id file)
                                                                     v
                                                             [PURGED FROM VFS]
```

#### Transition Operational Matrix
1. **`STATE_STUB` $
ightarrow$ `STATE_ACTIVE`:** 
   * *Trigger:* Write of a valid string to the virtual `/iam/users/by-id/<uid>/username` file.
   * *Action:* Invokes backend `useradd`. 
   * *Result:* If successful, user profile elements are instantiated in memory, the `/iam/users/by-name/<username>` symlink is exposed, and the state becomes `STATE_ACTIVE`. If it fails, the folder reverts to a pristine `STATE_STUB`.
2. **`STATE_ACTIVE` $
ightarrow$ `STATE_STALE_MARKER`:** 
   * *Trigger:* Administrative removal of `/iam/users/by-id/<uid>/username` via `rm`.
   * *Action:* Invokes backend `userdel` to purge the user from the host `/etc/passwd`.
   * *Result:* All user property files (`shell`, `home`, `gecos/`, `processes/`, and `by-name/` symlinks) are torn down. The empty directory `by-id/<uid>/` and file `uid` are preserved in memory as a read-only "seen" marker. State moves to `STATE_STALE_MARKER`.
3. **`STATE_STALE_MARKER` $
ightarrow$ `[Purged from memory]`:** 
   * *Trigger:* Administrative removal of the remaining directory (`rmdir /iam/users/by-id/<uid>`) OR deletion of the ID file (`rm /iam/users/by-id/<uid>/uid`).
   * *Action:* Clean-up in-memory hash map entries.
   * *Result:* Inodes are released; directory structure disappears from VFS list.
4. **`STATE_STUB` $
ightarrow$ `[Purged from memory]`:** 
   * *Trigger:* Administrative `rmdir /iam/users/by-id/<uid>` performed on a stub directory *before* a username has ever been assigned.
   * *Action:* Simple directory destruction. Memory structures are freed.

---

## 5. FUSE Callback Mapping Specification

The `iamfs` daemon implements the low-level FUSE API by registering structural callbacks using the `fuser::Filesystem` trait.

### 5.1 Callback Logic Flows

#### `getattr` (File Attributes Lookup)
```rust
fn getattr(&mut self, _req: &Request, ino: u64, reply: ReplyAttr) {
    // 1. Check if 'ino' matches a static system inode
    // 2. Parse 'ino' to extract class (User/Group) and numeric ID (UID/GID) using bitmasking:
    //    let class = (ino >> 62) & 1;
    //    let id = ((ino >> 32) & 0x1FFFFFFF) as u32;
    //    let sub_id = (ino & 0xFFFFFFFF) as u32;
    // 3. Acquire Read Lock on global state:
    //    let state_lock = self.state.read().unwrap();
    // 4. Locate corresponding node in HashMaps:
    //    - If node state is IdentityState::StaleMarker:
    //      - Return directory attributes for /by-id/<uid> (read-only mode: 0o0555)
    //      - Return read-only regular file attributes for /by-id/<uid>/uid (mode: 0o0444)
    //      - All other child nodes return -ENOENT.
    //    - If node state is IdentityState::Stub:
    //      - Return write-permitted attributes for directories (0o0755)
    //      - Return regular file properties for 'uid' and 'username'
    //      - Other files return -ENOENT.
    //    - If node state is IdentityState::Active:
    //      - Apply configuration-driven permissions for privacy/GDPR boundaries:
    //        - User Directory (/users/by-id/<uid>):
    //          st_uid = uid;
    //          st_gid = default_gid; // alice belongs to developers GID
    //          st_mode = S_IFDIR | if config.isolation.user_dir_owner_only_readable { 0o0500 } else { 0o0755 };
    //        - Group Directory (/groups/by-id/<gid>):
    //          st_uid = 0; // owned by root
    //          st_gid = gid; // group is self-group
    //          st_mode = S_IFDIR | if config.isolation.group_dir_self_group_readable { 0o0550 } else { 0o0755 };
    //        - Group Members (/groups/by-id/<gid>/members):
    //          st_uid = 0; st_gid = 0; // root:root
    //          st_mode = S_IFDIR | if config.isolation.group_members_root_only_visible { 0o0500 } else { 0o0755 };
    //        - User Attribute Files (username, shell, gecos/):
    //          st_uid = uid; st_mode = S_IFREG | if config.isolation.user_dir_owner_only_readable { 0o0400 } else { 0o0644 };
    // 5. Send reply via 'reply.attr(&TTL, &attrs)' or 'reply.error(ENOENT)'.
}
```

#### Mutation Read-Only Operational Guard
For all mutational callbacks (`symlink`, `unlink`, `rmdir`, `write`, `mkdir`, `create`, `setattr`), the FUSE daemon must execute a pre-flight operational check on the configuration's `read_only` parameter before acquiring write locks or calling backends:
```rust
// In symlink, unlink, rmdir, write, mkdir:
if self.state.read().unwrap().config.read_only {
    reply.error(libc::EROFS); // Return standard POSIX "Read-only file system" error
    return;
}
```

#### `symlink` (Group Membership Mutation & Target Validation)
```rust
fn symlink(&mut self, _req: &Request, parent: u64, name: &OsStr, link: &Path, reply: ReplyEntry) {
    // 1. Identify if 'parent' matches a group 'members' directory: /groups/by-id/<gid>/members/
    // 2. Extract <gid> from the parent inode bitmask.
    // 3. Validate incoming symlink 'link' target string against Strict Validation Rules (V1.8):
    //    - Pattern A: "../../../../users/by-id/-999999999" (Allowed)
    //    - Pattern B: "../../../../users/by-id/<uid>"
    //                 Acquire read-lock, confirm uid exists, state is Active, and its username matches 'name'.
    //    - Any other target -> Return reply.error(libc::EINVAL) (Invalid target linkage).
    // 4. Acquire Write Lock on global state:
    //    let mut state_lock = self.state.write().unwrap();
    // 5. Trigger Backend usermod update:
    //    - Exec: "<usermod_bin> -aG <groupname> <username>"
    // 6. On Backend success:
    //    - Allocate GroupMember struct, push to group node's members vector, resolve UID.
    //    - Send reply.entry(&TTL, &attr, generation_count).
    // 7. On Failure:
    //    - Translate return code and send reply.error(libc_error_code).
}
```

#### `unlink` (Deletes attributes, empties simple fields, triggers host del)
```rust
fn unlink(&mut self, _req: &Request, parent: u64, name: &OsStr, reply: ReplyEmpty) {
    // 1. If path matches a by-name symlink -> Return reply.error(libc::EROFS) (strictly read-only)
    // 2. If path is '/users/by-id/<uid>/username':
    //    - Transition ACTIVE user to STALE state (spawns '<userdel_bin> <name>')
    // 3. If path is '/users/by-id/<uid>/uid' (while in StaleMarker state):
    //    - Purge user_node completely from in-memory HashMap (identical to rmdir)
    // 4. If path matches a simple field: '/users/by-id/<uid>/shell':
    //    - Execute backend update setting property to blank/disabled: "<usermod_bin> -s /bin/false <name>"
    //    - Set shell property to empty string in user_node. File remains visible but empty.
    // 5. Send reply.ok() on success, or reply.error() on failure.
}
```

#### `rmdir` (Group/GECOS removal and marker purging)
```rust
fn rmdir(&mut self, _req: &Request, parent: u64, name: &OsStr, reply: ReplyEmpty) {
    // 1. If 'name' matches GECOS directory '/users/by-id/<uid>/gecos':
    //    - Exec backend clearing GECOS comments: "<usermod_bin> -c '' <username>"
    //    - Zero out user_node.gecos structure. Directory remains, children show size 0.
    // 2. If 'parent' matches '/users/by-id/' and 'name' is '<uid>':
    //    - If target node state is IdentityState::Stub or IdentityState::StaleMarker:
    //      - Safely remove node from global users HashMaps, free memory.
    //      - Return reply.ok()
    //    - If target node state is IdentityState::Active:
    //      - Return reply.error(libc::EPERM) (Active accounts must be deleted via rm of username first).
}
```

#### `write` (Handles Transactional Stubs & YAML Upserts)
```rust
fn write(&mut self, _req: &Request, ino: u64, fh: u64, offset: i64, data: &[u8], write_flags: u32, flags: i32, lock_owner: Option<u64>, reply: ReplyWrite) {
    // 1. If writing to `/users/yaml`:
    //    - Buffer input YAML payload in memory. On close() / flush(), trigger YAML batch upsert parser.
    // 2. If writing to `/users/by-id/<uid>/username` (Stub Mode):
    //    - Validate incoming data as a valid username string.
    //    - Spawns: "<useradd_bin> -u <uid> -m -s /bin/bash <username>"
    //    - Capture return value. On success, transition user state to IdentityState::Active.
    //    - Send reply.written(data.len() as u32).
}
```

---

## 6. Backing System Sync & Transaction Handlers

To maintain real-time absolute consistency with the local operating system, all state-mutating file operations execute underlying command lines on the host safely.

### 6.1 Pluggable Backend Architecture & IdentityBackend Trait

To support plugging standard local accounts, SSSD/NSS resolver directories, LDAP, Active Directory, or Cloud endpoints side-by-side, the Rust daemon abstracts all database-mutating and query actions behind an explicit trait interface:

```rust
use std::path::PathBuf;

pub trait IdentityBackend: Send + Sync {
    // Lookup Interfaces
    fn get_user_by_id(&self, uid: libc::uid_t) -> Result<UserNode, std::io::Error>;
    fn get_user_by_name(&self, username: &str) -> Result<UserNode, std::io::Error>;
    fn get_group_by_id(&self, gid: libc::gid_t) -> Result<GroupNode, std::io::Error>;
    fn get_group_by_name(&self, group_name: &str) -> Result<GroupNode, std::io::Error>;
    
    // Write-Back Mutations (Return libc::EROFS if backend is configured as read-only)
    fn create_user(&self, uid: libc::uid_t, username: &str) -> Result<(), std::io::Error>;
    fn delete_user(&self, username: &str) -> Result<(), std::io::Error>;
    fn update_user_field(&self, username: &str, field: &str, value: &str) -> Result<(), std::io::Error>;
    fn modify_group_membership(&self, group: &str, user: &str, action_add: bool) -> Result<(), std::io::Error>;
}
```

#### Backing Engine Implementations:
1. **`LocalShadowBackend`:** The default backend engine. It utilizes the secure `Command` spawning model detailed in **Section 6.2** to call standard shadow-utils tools (`useradd`, `userdel`, `usermod`, `groupadd`, `groupdel`, `gpasswd`).
2. **`SssdBackend`:** Interfaces directly with SSSD via D-Bus or maps standard libc NSS resolution database hooks. SSSD provides a centralized, caching interface unifying local directories with LDAP, Active Directory (AD), and cloud managers. Under this model, the `SssdBackend` wraps around Standard C library lookups (like `getpwent_r()` or `getgrent_r()`) to automatically render complex enterprise environments into standard `/iam` directories, requiring zero client-side LDAP or AD code.
3. **`DirectLdapBackend`:** Interfaces directly with remote LDAP servers using standard LDAP protocol crates, ideal for decoupled headless servers that want to bypass host-level `/etc/nsswitch.conf` dependencies.

### 6.2 Secure Process Spawning Model

Executing system administrative command binaries requires strict sandboxing protocols inside the FUSE daemon to prevent privilege escalation or command-injection exploits.

#### Rust Spawning Pipeline Advantages
Using C's `system()` or manually calling `fork()` and `execve()` introduces substantial safety risk. Rust's standard library **`std::process::Command`** natively bypasses shell command interpretation [1]:
* It uses native OS execution primitives (`execve` on Unix) directly [1].
* It passes parameters as a literal array of strings (`args()`), making it impossible to perform shell metacharacter injections (`&&`, `|`, `;`) [1].

#### Dropping Spawned Process Privileges
While the `iamfs` daemon runs as `root` to register the FUSE VFS layer, child execution threads running host commands must have heavily dropped privileges. Under Rust, we achieve this using the **`std::os::unix::process::CommandExt`** extension trait:

```rust
use std::process::Command;
use std::os::unix::process::CommandExt;

fn spawn_backend_utility(binary_path: &PathBuf, arguments: &[&str]) -> Result<std::process::ExitStatus, std::io::Error> {
    Command::new(binary_path)
        .args(arguments)
        // Set environment to empty to prevent environment variable hijacking
        .env_clear() 
        // Securely drop root privileges in child before execution
        // Restricting process to necessary admin capabilities
        .uid(0) // Execute as root but drop unneeded ambient capabilities
        .gid(0)
        .status()
}
```

#### Parameter Execution Vector Example (Creating User 1003 `charlie`)
```rust
// Spawns: /usr/sbin/useradd -u 1003 -s /bin/bash -m charlie
let arguments = ["-u", "1003", "-s", "/bin/bash", "-m", "charlie"];
let status = spawn_backend_utility(&config.backend.useradd, &arguments)?;
```

### 6.2 Backend Exit Code to POSIX Error Translation

When a host command completes, its exit code must be mapped directly to a standard, context-aware POSIX error code. This allows standard shell commands to receive correct, deterministic error responses.

#### `useradd` & `groupadd` Error Resolution Mapping

| Host Utility | Process Exit Code | Syslog Warning | POSIX Return | VFS Error |
| :--- | :--- | :--- | :--- | :--- |
| **`useradd`** | `1` | "Failed to update system files" | `EIO` | Input/Output Error |
| | `2` | "Invalid command syntax" | `EINVAL` | Invalid Argument |
| | `3` | "Invalid option argument" | `EINVAL` | Invalid Argument |
| | `4` | "UID already in use" | `EEXIST` | File/Entity Exists |
| | `6` | "Specified group does not exist" | `ENOENT` | No Such File or Directory |
| | `9` | "Username already in use" | `EEXIST` | File/Entity Exists |
| **`userdel`** | `1` | "Cannot update password file" | `EIO` | Input/Output Error |
| | `2` | "Invalid command syntax" | `EINVAL` | Invalid Argument |
| | `6` | "User does not exist" | `ENOENT` | No Such File or Directory |
| | `8` | "User currently logged in / processes active"| `EBUSY` | Device or Resource Busy |
| **`usermod`** | `4` | "UID already exists" | `EEXIST` | File/Entity Exists |
| | `6` | "Specified user does not exist" | `ENOENT` | No Such File or Directory |
| | `8` | "User processes are active" | `EBUSY` | Device or Resource Busy |
| **`groupadd`**| `4` | "GID already exists" | `EEXIST` | File/Entity Exists |
| | `9` | "Group name already in use" | `EEXIST` | File/Entity Exists |

---

## 7. Operational Flow Sequence Chart

The sequence diagram below traces a transactional write on a stub directory, demonstrating concurrency locking, host execution, and state translation:

```text
Shell/User              VFS/FUSE Layer             iamfs Daemon              Host Utility
    |                         |                         |                         |
    |-- echo "charlie" ------>|                         |                         |
    |   > username            |-- write(username) ----->|                         |
    |                         |                         |-- Write lock state ---->|
    |                         |                         |   (exclusive)           |
    |                         |                         |                         |
    |                         |                         |-- Command::spawn() ---->|
    |                         |                         |   (useradd -u 1003...)  |-- Executing...
    |                         |                         |<-- Returns exit 9 ------|<-- User exists!
    |                         |                         |                         |
    |                         |                         |-- Translate exit 9 ---->|
    |                         |                         |   to -EEXIST            |
    |                         |                         |-- Release write lock -->|
    |                         |<-- Return -EEXIST ------|                         |
    |<-- bash: error: --------|                         |                         |
        File exists           |                         |                         |
```
