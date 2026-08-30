# Executable Specification - Part B: Mock Backend Dataset Schema (Step 3)

**Version:** 1.0.0 (Unprivileged Container-Safe Testing Specification)  
**Reference Specification:** Abstract Design Document Version 1.9.0 & FUSE Rust Design Document Version 2.1.0

---

## 1. Introduction & Objectives

Testing a user and group virtual filesystem typically requires root privileges and active modifications of host configuration files (like `/etc/passwd` and `/etc/group`), making automated test execution in CI/CD pipelines and sandboxed containers difficult and risky.

To address this, **Step 3 (Executable Specification) Part B** defines a completely self-contained, in-memory **Mock Backend Engine**. 
* **Zero-Root Dependency:** Allows the entire BATS test suite to run in unprivileged containers or user namespaces without mutating host user tables.
* **Deterministic Layouts:** Defines a clear, declaratively mapped configuration file (`mock_data.yaml`) that specifies the initial users, groups, and process ownership trees.
* **Exact Test Alignment:** Provides the exact dataset required to satisfy the assertions in `iamfs-read-only-tests.bats`.

---

## 2. Mock Configuration Schema (`mock_data.yaml`)

When the filesystem configuration `iamfs.conf` is loaded with `backend.engine: "mock"`, the driver expects an additional parameter pointing to a mock dataset file.

### 2.1 YAML Dataset Schema

The `mock_data.yaml` is a serialized file containing arrays of users and groups, alongside their respective property tables and process lists.

```yaml
# /etc/iamfs/mock_data.yaml
# Declarative, isolated system state for unprivileged testing

users:
  - uid: 1001
    username: "alice"
    shell: "/bin/bash"
    home: "/home/alice"
    gecos:
      full_name: "Alice Smith"
      room_number: "204"
      office_phone: "555-0101"
      home_phone: "555-0102"
    processes:
      - pid: 4012
      - pid: 5109

  - uid: 1002
    username: "bob"
    shell: "/bin/zsh"
    home: "/home/bob"
    gecos:
      full_name: "Bob Jones"
      room_number: "305"
      office_phone: "555-0201"
      home_phone: ""
    processes:
      - pid: 6023

groups:
  - gid: 2001
    name: "developers"
    members:
      - username: "alice"
        resolved_uid: 1001
      - username: "bob"
        resolved_uid: 1002
      - username: "stale_user"
        resolved_uid: -999999999  # Represents a stale or unmappable database entry
```

---

## 3. Rust Data Structures & Serialization Mapping

The Rust FUSE daemon deserializes this structure at initialization time into standard library collections.

```rust
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct MockGecos {
    pub full_name: String,
    pub room_number: String,
    pub office_phone: String,
    pub home_phone: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct MockProcess {
    pub pid: u32,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct MockUser {
    pub uid: u32,
    pub username: String,
    pub shell: String,
    pub home: String,
    pub gecos: MockGecos,
    pub processes: Vec<MockProcess>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct MockMember {
    pub username: String,
    pub resolved_uid: i64, // Supports negative sentinel -999999999
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct MockGroup {
    pub gid: u32,
    pub name: String,
    pub members: Vec<MockMember>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct MockDataset {
    pub users: Vec<MockUser>,
    pub groups: Vec<MockGroup>,
}
```

---

## 4. Rust Trait Implementation (`IdentityBackend`)

The mock backend wraps this parsed dataset, translating standard read-only querying methods of the `IdentityBackend` trait into clean, thread-safe memory reads on the in-memory vectors.

```rust
use std::sync::Arc;

pub struct MockBackend {
    dataset: MockDataset,
}

impl MockBackend {
    pub fn new(path: &std::path::Path) -> Result<Self, std::io::Error> {
        let file = std::fs::File::open(path)?;
        let dataset: MockDataset = serde_yaml::from_reader(file)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        Ok(MockBackend { dataset })
    }
}

impl IdentityBackend for MockBackend {
    fn get_user_by_id(&self, uid: libc::uid_t) -> Result<UserNode, std::io::Error> {
        if let Some(user) = self.dataset.users.iter().find(|u| u.uid == uid as u32) {
            Ok(UserNode {
                uid: user.uid,
                username: user.username.clone(),
                shell: user.shell.clone(),
                home: user.home.clone(),
                gecos: GecosFields {
                    full_name: user.gecos.full_name.clone(),
                    room_number: user.gecos.room_number.clone(),
                    office_phone: user.gecos.office_phone.clone(),
                    home_phone: user.gecos.home_phone.clone(),
                },
                state: IdentityState::Active,
            })
        } else {
            Err(std::io::Error::new(std::io::ErrorKind::NotFound, "User not found"))
        }
    }

    fn get_user_by_name(&self, username: &str) -> Result<UserNode, std::io::Error> {
        if let Some(user) = self.dataset.users.iter().find(|u| u.username == username) {
            self.get_user_by_id(user.uid)
        } else {
            Err(std::io::Error::new(std::io::ErrorKind::NotFound, "User not found"))
        }
    }

    fn get_group_by_id(&self, gid: libc::gid_t) -> Result<GroupNode, std::io::Error> {
        if let Some(group) = self.dataset.groups.iter().find(|g| group.gid == gid as u32) {
            let members = group.members.iter().map(|m| GroupMember {
                username: m.username.clone(),
                resolved_uid: if m.resolved_uid == -999999999 {
                    Some(-999999999 as libc::uid_t)
                } else {
                    Some(m.resolved_uid as libc::uid_t)
                },
            }).collect();

            Ok(GroupNode {
                gid: group.gid,
                name: group.name.clone(),
                members,
                state: IdentityState::Active,
            })
        } else {
            Err(std::io::Error::new(std::io::ErrorKind::NotFound, "Group not found"))
        }
    }

    fn get_group_by_name(&self, group_name: &str) -> Result<GroupNode, std::io::Error> {
        if let Some(group) = self.dataset.groups.iter().find(|g| g.name == group_name) {
            self.get_group_by_id(group.gid)
        } else {
            Err(std::io::Error::new(std::io::ErrorKind::NotFound, "Group not found"))
        }
    }

    // Since we are validating read-only execution first, all mutation methods instantly return EROFS
    fn create_user(&self, _uid: libc::uid_t, _username: &str) -> Result<(), std::io::Error> {
        Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "Read-only mode active"))
    }

    fn delete_user(&self, _username: &str) -> Result<(), std::io::Error> {
        Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "Read-only mode active"))
    }

    fn update_user_field(&self, _username: &str, _field: &str, _value: &str) -> Result<(), std::io::Error> {
        Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "Read-only mode active"))
    }

    fn modify_group_membership(&self, _group: &str, _user: &str, _action_add: bool) -> Result<(), std::io::Error> {
        Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "Read-only mode active"))
    }
}
```

---

## 5. BATS Execution Environment Mapping

To run BATS testing inside an unprivileged test container:
1. **Initialize Mock Dataset:** Generate the above `mock_data.yaml` inside `/tmp/etc/mock_data.yaml`.
2. **Mount System Under Test:** Mount `iamfs` targeting a local user directory as the mount point:
   ```bash
   iamfs -o config=/tmp/etc/iamfs.conf,ro /tmp/iam_mount
   ```
3. **Assert:** Run `bats iamfs-read-only-tests.bats`. FUSE processes standard VFS calls from Bash and passes them to the `MockBackend`, yielding deterministic and unprivileged file verification.
