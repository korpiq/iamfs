# Abstract Design Document: `/iam` (Identity and Access Management Filesystem)

**Version:** 1.9 *(GDPR-compliant permission boundaries, minimal read-only execution, and pluggable backend interfaces)*


## Changelog

| Version | Date | Description |
| :--- | :--- | :--- |
| 1.9 | 2026-08-30 | Introduced a secure, minimal read-only execution mode. Configured robust GDPR-compliant default permissions (user-only readable profile folders, self-group readable groups, and root-only visible group members rosters). Integrated conceptual alignment with pluggable backends and the Unix NSS/SSSD ecosystem. |
| 1.8 | 2026-08-30 | Declared all name-to-id mapping symlinks under `by-name/` as strictly read-only virtual views. Enforced strict symlink target validation in group `members/` directories, rejecting any target that does not resolve to the negative sentinel ID `-999999999` or the correct user ID folder corresponding to the member's username. |
| 1.7 | 2026-08-30 | Replaced named sockets (`S_IFSOCK`) with regular virtual files (`S_IFREG`) for YAML streams to guarantee compatibility with FUSE VFS read/write operations. Introduced a stale bookkeeping state where deleting the `username`/`name` file deletes the backing identity but leaves the ID directory and ID file as "seen" markers. Configured `rmdir` on the ID directory or deleting the ID file to purge these markers. Configured removal of simple field files and `gecos/` to clear backend fields. |
| 1.6 | 2026-08-30 | Added named socket interfaces (`./yaml` and `by-id/*/yaml`) to `users/` and `groups/` directories to support atomic bulk read/writes and single-record YAML patching. |
| 1.5 | 2026-08-30 | Added Section 5: Prior Works detailing historically related virtual filesystems (Plan 9 /adm, Procfs, Erlang efuse, and UserFS) with links. |
| 1.4 | 2026-08-30 | Replaced `4294967295` with `-999999999` as the sentinel ID for stale group members. Converted all virtual internal symlinks inside `iamfs` to relative paths (`../../../../users/by-id/...`) to ensure compatibility across arbitrary mount points. |
| 1.3 | 2026-08-30 | Added support for representing unmappable/stale backing group entries as dangling symlinks to sentinel ID `4294967295`. |
| 1.2 | 2026-08-30 | Prior baseline specification with in-memory transactional stubs and standard group membership. |

---

## 1. Vision & Core Philosophy

The `/iam` filesystem brings the Unix philosophy of "everything is a file" to system identity, group mechanics, and security boundary management [1].

By exposing identities as a dynamic, stateful virtual filesystem, it replaces opaque binary utilities (`useradd`, `usermod`, `gpasswd`) and raw text files (`/etc/passwd`, `/etc/group`) with standard file-system primitives (`mkdir`, `rmdir`, `ln -s`, `rm`) [1].

### Core Tenets

* **Secure-by-Default (Privacy Boundaries):** In alignment with modern data protection regulations (such as GDPR), `iamfs` implements a "zero-trust" local permission model by default [2]. User directories are locked down to their respective owners, and group memberships are restricted from local harvesting [2].
* **Minimalist Run Modes:** The filesystem supports a strict, minimal **Read-Only Mode** as its baseline operational state. This decouples user retrieval (VFS query) from transactional state writing, serving as an optimal starting point for secure, non-mutating auditing deployments.

---

## 2. Global Namespace & Scalability Boundaries

The chosen mount point is `/iam` [2]. This design establishes a strict hierarchical isolation layer between core identity abstractions (Users/Groups) and future security frameworks (SELinux, Capabilities, ACLs) [2].

### Pluggable Architecture & NSS/SSSD Alignment

A central goal of `iamfs` is to act as a unified, pluggable VFS wrapper over heterogeneous identity providers (such as local `/etc/passwd` shadow files, LDAP directories, Active Directory, Okta, or Cloud identity services). 

#### 1. Leveraging standard Unix Resolver Ecosystem (SSSD/NSS)
In standard Linux environments, **NSS (Name Service Switch)** and **SSSD (System Security Services Daemon)** already provide a robust, caching, and pluggable identity-unification layer. SSSD unifies local accounts, LDAP, Active Directory, and Kerberos behind the standard C library name service APIs (such as `getpwnam()` and `getgrgid()`).
* **By-Default NSS Delegation:** In its default configuration, `iamfs` reads user and group metadata directly from standard libc database interfaces [2]. This means `iamfs` **automatically inherits** whatever pluggable backend adapters are active on the host system via `/etc/nsswitch.conf` and SSSD, with zero client-side AD/LDAP code required [2].

#### 2. Pluggable FUSE Provider Architecture
For environments requiring decoupled identity mapping or customized read-write adapters (such as directly syncing with a REST API without configuring the local host’s `/etc/nsswitch.conf`), `iamfs` establishes a modular backend interface. Under the hood, the daemon abstracts all read and write pipelines behind a pluggable interface:
* **The `IdentityBackend` Trait:** Allows compiling or dynamically loading specialized backend adapters (such as `LocalShadow`, `SssdClient`, or `DirectLdap`), decoupling the FUSE VFS layout from the underlying storage mechanism.

### Scope Boundaries

### Scope Boundaries

* **In-Scope (Phase 1):** Real-time translation of POSIX local system users, groups, process ownership states, and membership relationships into directory structures [2].

* **Out-of-Scope (Future-Proofed):** Hooks for Mandatory Access Control (MAC) environments like `/iam/mac/selinux/` or `/iam/mac/apparmor/` [2]. These directories are reserved in the namespace but left completely unimplemented during early development [2].

---

## 3. Directory Layout Specification

```text
/iam/
├── users/
│   ├── yaml             <- Regular File [-rw-rw-rw-] for multi-record operations (bulk read/batch upsert)
│   ├── by-id/
│   │   └── 1001/        <- User profile folder. Mode: [r-x------] (owned by 1001:default_gid), readable only by Alice.
│   │       ├── yaml     <- Regular File [-rw-rw-rw-] for single-record operations (read/patch write)
│   │       ├── username         <- Regular file [r--------] containing string "alice"
│   │       ├── uid              <- Regular file [r--------] containing string "1001"
│   │       ├── shell            <- Regular file [r--------] containing string "/bin/bash"
│   │       ├── home             <- Symlink [lrwxrwxrwx] targeting the host path (e.g., -> /home/alice)
│   │       ├── gecos/           <- GECOS folder. Mode: [r-x------] (owned by 1001), readable only by Alice.
│   │       │   ├── full_name    <- Regular file [r--------] containing string "Alice Smith"
│   │       │   ├── room_number  <- Regular file [r--------]
│   │       │   ├── office_phone <- Regular file [r--------]
│   │       │   └── home_phone   <- Regular file [r--------]
│   │       └── processes/       <- Virtual directory tracking live states. Mode: [r-x------]
│   │           ├── 4012 -> /proc/4012
│   │           └── 5109 -> /proc/5109
│   └── by-name/
│       └── alice -> ../by-id/1001
├── groups/
│   ├── yaml             <- Regular File [-rw-rw-rw-] for multi-record operations (bulk read/batch upsert)
│   ├── by-id/
│   │   └── 2001/        <- Group folder. Mode: [r-xr-x---] (owned by root:2001), readable only by developers.
│   │       ├── yaml     <- Regular File [-rw-rw-rw-] for single-record operations (read/patch write)
│   │       ├── name             <- Regular file [r--r-----] containing string "developers"
│   │       ├── gid              <- Regular file [r--r-----] containing string "2001"
│   │       └── members/         <- Virtual directory. Mode: [r-x------] (owned by root:root), visible only to ROOT.
│   │           ├── alice -> ../../../../users/by-id/1001
│   │           ├── bob -> ../../../../users/by-id/1002
│   │           └── stale_user -> ../../../../users/by-id/-999999999  <- Dangling symlink representing a stale/unmappable group member
│   └── by-name/
│       └── developers -> ../by-id/2001
└── mac/                         <- Reserved namespace directory (Out-of-Scope)
```

---

## 4. Operational & Transactional Mechanics

### Security & GDPR-Compliant Permissions

To address modern security hygiene and privacy frameworks (like GDPR), `iamfs` strictly segregates identity visibility through local VFS permissions by default:

1. **User Folder Isolation:**
   * A user's profile directory (`/iam/users/by-id/<uid>/`) is owned by `<uid>:<default_gid>`.
   * Its default directory permissions are **`0500`** (or **`0700`** in active read-write mode), restricting access so that **only that specific user (and root)** can list or read their individual shell, home, or GECOS demographics files.
   * Other local system users attempting to access another user's folder are immediately rejected with **`EACCES`** (Permission denied) at the kernel VFS layer.

2. **Group Visibility & Roster Protection:**
   * A group profile directory (`/iam/groups/by-id/<gid>/`) is owned by `root:<gid>`.
   * Its directory permissions are **`0550`**, allowing members of that group to list and query the group configuration files (e.g., `name` or `gid`), verifying their own membership associations.
   * **Roster Protection:** To prevent malicious local users from harvesting complete group membership rosters, the `/iam/groups/by-id/<gid>/members/` subdirectory is owned by `root:root` with permissions **`0500`** (or **`0700`** in read-write mode). This guarantees that **only root (UID 0) can read the symlinks inside `members/`**, while regular users cannot list other members.

3. **Global Configurable Overrides:**
   * These permission layers are fully configurable via the system's central configuration file. Administrators can customize or loosen these defaults (e.g., mapping folders as world-readable `0755` for legacy compatibility) by toggling standard boolean flags in `iamfs.conf`.

### Minimal Read-Only Operational Mode

The primary and most secure deployment profile of `iamfs` is **Read-Only Mode**:
* **Baseline Development Target:** To minimize complexity, the initial phase of deployment strictly implements a read-only query-only driver.
* **VFS Level Enforcement:** When running in this mode, any standard operational callback that modifies the state of the directory tree (`mkdir`, `rmdir`, `symlink`, `unlink`, `rename`, `write` on attribute files) bypasses the backend sync handlers entirely and returns **`EROFS`** (Read-only file system) directly to the kernel, ensuring absolute preservation of the backing database.

### User Creation

User provisioning follows a transactional stub pattern:

1. Admin runs `mkdir /iam/users/by-id/1003` to generate a structural user stub containing only the `uid` file and an uninitialized `username` file.
2. Admin runs `echo "charlie" > /iam/users/by-id/1003/username` [5].
3. **Execution & VFS Error Reporting:** The filesystem intercepts this write call and triggers the host backend utility (`useradd`) [6].
   * **On Success:** `iamfs` populates the remaining nodes (`shell`, `home` symlink, `gecos/`) and creates the symlink `/iam/users/by-name/charlie -> ../by-id/1003` [6].
   * **On Failure:** The backend error is captured [6]. `iamfs` rejects the write operation, returning standard POSIX error codes (e.g., `ENOSPC` if disk full, `EINVAL` if name is invalid) directly to the calling shell [6]. The directory immediately falls back to its clean "stub" state in memory to preserve absolute system accuracy [6].

### Group Creation

Group provisioning follows the identical transactional stub pattern [7]:

1. Admin runs `mkdir /iam/groups/by-id/2001` to generate a structural group stub containing *only* the `gid` file [7].
2. Admin runs `echo "developers" > /iam/groups/by-id/2001/name`. This action triggers `groupadd` behind the scenes [7].
3. If it fails, standard POSIX errors are reported and the directory drops back to a simple stub [7]. If it succeeds, the `members/` directory is exposed and the `/iam/groups/by-name/developers` virtual symlink is initialized [7].

### Group Membership Mutation

* **Adding a User:** Admin runs `ln -s ../../../../users/by-id/1001 /iam/groups/by-id/2001/members/alice` [8]. The filesystem converts this into a group modification execution (`usermod -aG` or equivalent) [8].
* **Removing a User:** Admin runs `rm /iam/groups/by-id/2001/members/alice` [8].

#### Strict Symlink Target Validation Rules
To prevent namespace pollution and maintain the semantic integrity of the directory layout, the virtual filesystem enforces strict validation checks inside `/iam/groups/by-id/<gid>/members/` at the VFS level during any `symlink(target, linkpath)` system call:
1. **Allowed Targets:** When creating a symbolic link named `<username>` inside `/iam/groups/by-id/<gid>/members/`, the incoming symlink `target` string must match exactly one of the following two structural patterns:
   * **The Sentinel Target:** `../../../../users/by-id/-999999999` (the negative sentinel signifier representing stale or unmappable records).
   * **The Correct User ID Mapping:** `../../../../users/by-id/<uid>`, where `<uid>` corresponds to the actual, active user ID of the account whose name matches the symlink filename `<username>`.
2. **Rejection & Error Handling:** Any attempt to symlink a member to a target that is syntactically different (e.g., pointing to an absolute path, an external file system, or a mismatching user directory such as symlinking `bob` to `/iam/users/by-id/1001` where 1001 is `alice`) must fail immediately. The VFS call will be rejected by the FUSE daemon, returning **`EINVAL`** (Invalid argument) to the calling process.

### Read-Only Virtual Name-To-ID Mappings (`by-name/`)

To prevent admin configurations from diverging from the source of truth, all symbolic links populated inside `/iam/users/by-name/` and `/iam/groups/by-name/` are **strictly read-only virtual views**:
* **Reactive Lifecycle:** These name-based symbolic links are populated, renamed, and cleaned up automatically and reactively by the filesystem in response to backend user or group actions.
* **Write/Modification Denials:** Any administrative attempt to directly unlink (`rm`), rename (`mv`), create (`ln -s`), or edit any symlink within `/iam/users/by-name/` or `/iam/groups/by-name/` will fail immediately with **`EROFS`** (Read-only file system) or **`EPERM`** (Operation not permitted). Directory mutations are only allowed under `/iam/users/by-id/` and `/iam/groups/by-id/`.

### Handling Stale/Orphaned Group Members

When parsing backing group records (e.g., from `/etc/group` or LDAP databases), `iamfs` may encounter member identifiers (usernames or UIDs) that no longer exist or cannot be mapped to any active user account on the system. To represent these stale entries cleanly within a standard-compliant directory layout:

1. **Mapping to a Dangling Target:** The virtual filesystem exposes these unmappable members as symbolic links inside `/iam/groups/by-id/<gid>/members/<username>` pointing to `/iam/users/by-id/-999999999`.
2. **Sentinel Selection Criteria:** The value `-999999999` is selected as the sentinel UID because:
   * **POSIX Reservation:** Under POSIX, `-1` cast to the unsigned `uid_t` type is reserved to indicate an invalid owner or "no change" in system calls such as `chown()`. Thus, no valid system user can ever be assigned this UID.
   * **Collision Prevention:** It avoids collision with valid system accounts. Contrast this with `65534` (historically `nobody` on some systems), which is often a real, active user database entry; mapping to a real user would mistakenly resolve the symlink and grant unintended group-mapping context.
   * **Guaranteed Dangling State:** Since the relative target `../../../../users/by-id/-999999999` is guaranteed never to exist in the `users/by-id/` directory, the symlink will always remain "dangling" (unresolved).
3. **VFS Semantics:**
   * A call to `lstat()` or `readdir()` on the `members/` directory list will successfully return the stale member name and show it as a symlink.
   * A call to `stat()` or an attempt to read through or traverse the symlink will fail with a standard `ENOENT` (No such file or directory) error, confirming its dangling status.
   * Admin-initiated removal of the stale member via `rm /iam/groups/by-id/<gid>/members/<username>` is fully supported and triggers the backend removal (such as `gpasswd -d` or equivalent) of the unmappable user from the group.

### YAML Virtual File Operations (Bulk and Single-Record)

To facilitate high-performance scripting, automation, and bulk integration, `iamfs` exposes regular, virtual file interfaces named `yaml` at both the collection level (`/iam/users/yaml`, `/iam/groups/yaml`) and individual record level (`/iam/users/by-id/<uid>/yaml`, `/iam/groups/by-id/<gid>/yaml`). 

By representing these streams as regular files (`S_IFREG`) instead of named sockets (`S_IFSOCK`), the FUSE daemon natively captures standard filesystem `read()`, `write()`, and `truncate()` calls, resolving kernel network-subsystem routing conflicts.

#### 1. Multi-Record Collection-Level Files (`./yaml`)

These virtual files provide an interface for batch user and group synchronization:
* **Bulk Read Semantics:**
  * Opening and reading `/iam/users/yaml` or `/iam/groups/yaml` generates and streams a single, unified YAML document containing all current user or group database entries as an array of dictionaries.
* **Batch Upsert/Patch (Non-Destructive) Semantics:**
  * Writing a YAML payload to `/iam/users/yaml` or `/iam/groups/yaml` initiates a batch merge.
  * **Additive/Touch Constraint:** This write operation is strictly non-destructive. Only user or group records explicitly defined in the uploaded YAML are modified or created. Existing system records omitted from the YAML stream are completely untouched.
  * **Field Patching:** Within each targeted record, only the explicitly declared keys are written to the backend database. Omitted properties preserve their pre-existing system values.

#### 2. Single-Record Individual Files (`by-id/*/yaml`)

These files map directly to a single, localized identity context:
* **Record Read Semantics:**
  * Reading from `/iam/users/by-id/<uid>/yaml` or `/iam/groups/by-id/<gid>/yaml` returns a serialized dictionary of all metadata fields corresponding to that specific record.
* **Atomic Patch Semantics:**
  * Writing a YAML dictionary to a single record file acts as an atomic, multi-field patch.
  * **Selective Mutation:** Only specified key-value pairs are updated. For example, writing `shell: /bin/zsh` to user 1001's `yaml` file updates their shell field in the host system, leaving their home path and GECOS properties untouched.
  * **Single-Call Atomicity:** All specified mutations are packed and executed through a single backend transaction (invoking the host utility once), preventing system state inconsistencies.

---

## 5. Account Lifecycle and Deletion Mechanics

Rather than relying on generic recursive deletions which can break virtual node hierarchies, `iamfs` defines granular file-level unlinking and directory removal semantics to manage the life stages of accounts and system properties.

### Account Deletion & Stale Bookkeeping Lifecycle

Traditional Unix tools like `rm -r` perform individual `unlink()` operations on children before removing a directory, which risks breaking dynamic virtual nodes or corrupting system states mid-transaction. To maintain absolute consistency, `iamfs` overrides file-unlinking and directory-removal primitives under `by-id/`:

#### 1. Account Deletion (Removing the Name File)
* Running **`rm /iam/users/by-id/<uid>/username`** or **`rm /iam/groups/by-id/<gid>/name`** initiates account deletion.
* The filesystem intercepts the `unlink()` call on the name file and executes the backing system deletion process (`userdel` or `groupdel`).
* **Transition to Stale State:** 
  * The actual account database record is purged from the host system (`getent` searches will no longer return the entry).
  * However, `iamfs` **preserves** the corresponding ID folder (`/iam/users/by-id/<uid>/` or `/iam/groups/by-id/<gid>/`) and its respective `uid`/`gid` text file in memory.
  * All other dynamic, contextual nodes (such as `shell`, `home`, `gecos/`, `processes/`, and `/iam/users/by-name/<name>` symlinks) are cleanly unlinked.
  * The remaining empty ID folder and `uid`/`gid` file act as read-only, persistent in-memory markers of a "stale seen" record.

#### 2. Stale Bookkeeping Cleansing (Removing the ID Directory or ID File)
* To completely delete the stale bookkeeping entry and free the in-memory virtual directory node, the administrator can perform either of the following identical actions:
  * Run **`rmdir /iam/users/by-id/<uid>`** (or `/iam/groups/by-id/<gid>`)
  * Run **`rm /iam/users/by-id/<uid>/uid`** (or `/iam/groups/by-id/<gid>/gid`)
* Both actions are treated as identical administrative signals. `iamfs` intercepts these VFS operations, purges the internal in-memory stale marker from its virtual tracking tables, and removes the ID directory entirely from `/iam`.

### Field Truncation and Bulk Clearing Semantics

Admins can manipulate individual user properties directly using file deletion commands rather than text redirection, translating standard system primitives into backend database mutations.

#### 1. Emptying a Simple Field File
* Running **`rm /iam/users/by-id/<uid>/<field>`** (e.g., `rm /iam/users/by-id/1001/shell`) does not remove the file node from the VFS namespace.
* Instead, `iamfs` intercepts the `unlink()` call on a simple property node, empties the corresponding field in the host record (setting it to an empty string, null, or default system configuration), and keeps the empty virtual file file node active.

#### 2. Bulk GECOS Clearing (Directory Removal)
* Running **`rmdir /iam/users/by-id/<uid>/gecos`** does not permanently delete the `gecos/` directory from the namespace.
* Instead, the filesystem intercepts the `rmdir()` call, leaves the `gecos/` folder structure intact, and atomically clears/empties all child informational fields (`full_name`, `room_number`, `office_phone`, and `home_phone`) in the host database record.

---

## 6. Prior Works & System Identity Filesystems

The concept of representing system configuration, identities, and process ownership boundaries as a dynamic file hierarchy builds on several historical precedents in Unix-like systems and virtual filesystem designs:

* **Plan 9 from Bell Labs (`/adm` namespace & 9P server mechanics):** Plan 9 pioneered the absolute unification of resources under a single file-oriented protocol (9P). Administrative configurations like user database changes and authentication sessions are managed entirely via filesystem interfaces (e.g., `/adm/users` and userspace authentication agents like `factotum`). Rather than running custom administrative CLI tools, administrators query and modify systems via standard file reads and writes.
  * *Reference:* [Adding A New User - Plan 9 Wiki](https://9p.io/wiki/plan9/adding_a_new_user/index.html)

* **Linux Procfs (`/proc` virtual filesystem):** Procfs is the standard Unix-like interface that exposes kernel data structures and active system execution state as standard directories and files (e.g., `/proc/<pid>`). This is the primary structural inspiration for the virtual `processes/` tracking layer inside `iamfs` (such as `/iam/users/by-id/<uid>/processes/<pid> -> /proc/<pid>`), mapping active kernel states directly to a dynamic directory structure.
  * *Reference:* [Procfs - Wikipedia](https://en.wikipedia.org/wiki/Procfs)

* **Erlang efuse's `efuse_erlfs` Virtual Filesystem:** The `erlang-efuse` and `elixir-userfs` libraries implement virtual file representations of live Erlang virtual machine state via FUSE. Specifically, the `efuse_erlfs` implementation provides a `pids` directory containing a virtual directory for every active Erlang process, showcasing the dynamic representation of runtime and user process boundaries as standard filesystem nodes.
  * *Reference:* [erlang-efuse Repository - GitHub](https://github.com/mwri/erlang-efuse)

* **Academic & Reference FUSE Implementations (`UserFS` / `configfs`):** Academic prototypes of userspace filesystems have historically experimented with dynamic, folder-based representation of system users and their active execution boundaries. Similarly, the Linux kernel's native `configfs` allows administrative control over kernel objects using standard filesystem primitives (`mkdir` to create, `rmdir` to delete, etc.), verifying the robustness of using VFS operations to trigger backend state changes.
  * *Reference:* [Filesystem in Userspace - Wikipedia](https://en.wikipedia.org/wiki/Filesystem_in_Userspace)

---

## 7. Development Roadmap Blueprint

To ensure stable implementation, each phase must explicitly cite and derive its requirements from the exact structural rules defined in the preceding document step. No phase can implement unmapped behaviors [9].

```text
+-----------------------------------------------------------+
| [Step 1] Abstract Design Document (Current)               |
| Defines namespace rules, symlink patterns, and structures.|
+-----------------------------------------------------------+
                              |
                              v
+-----------------------------------------------------------+
| [Step 2] FUSE Implementation Design                       |
| Explicitly maps Step 1 directories to FUSE memory tables. |
+-----------------------------------------------------------+
                              |
                              v
+-----------------------------------------------------------+
| [Step 3] Executable Specification                         |
| Translates Step 2 designs into concrete functional API    |
| tests verifying file-node creation properties.            |
+-----------------------------------------------------------+
                              |
                              v
+-----------------------------------------------------------+
| [Step 4] Production Driver (FUSE Local / Plugin Layer)    |
| Connects Step 3 test suites directly to live Unix kernels |
| or backing engine targets (e.g., Pluggable LDAP).         |
+-----------------------------------------------------------+
```
