use fuser::{
    Config, Errno, FileAttr, FileHandle, FileType, Filesystem, Generation, INodeNo, LockOwner,
    MountOption, OpenFlags, ReplyAttr, ReplyData, ReplyDirectory, ReplyEntry, Request, SessionACL,
};
use std::ffi::OsStr;
use std::time::{Duration, UNIX_EPOCH};

const TTL: Duration = Duration::from_secs(1);

// Static inode table (per docs/iamfs-fuse-rust-design.md §3.2)
const INO_USERS_BY_ID: u64 = 3;
const INO_USERS_BY_NAME: u64 = 4;
const INO_GROUPS_BY_ID: u64 = 7;

// User attribute sub-IDs (per docs/iamfs-fuse-rust-design.md §3.1)
const SUB_USERNAME: u64 = 1;
const SUB_SHELL: u64 = 3;
const SUB_USER_YAML: u64 = 5;
const SUB_BY_NAME_LINK: u64 = 0xFFFF; // virtual symlink in users/by-name/

// Group sub-IDs (per docs/iamfs-fuse-rust-design.md §3.1)
const SUB_MEMBERS_DIR: u64 = 3;

// (parent_ino, name, child_ino, kind)
const STATIC_ENTRIES: &[(u64, &str, u64, FileType)] = &[
    (1, "users",   2, FileType::Directory),
    (1, "groups",  6, FileType::Directory),
    (1, "mac",    10, FileType::Directory),
    (2, "by-id",   3, FileType::Directory),
    (2, "by-name", 4, FileType::Directory),
    (2, "yaml",    5, FileType::RegularFile),
    (6, "by-id",   7, FileType::Directory),
    (6, "by-name", 8, FileType::Directory),
    (6, "yaml",    9, FileType::RegularFile),
];

// Mock groups (per docs/iamfs-mock-spec.md §2)
struct MockMember {
    username: &'static str,
    uid: u32,
}

struct MockGroup {
    gid: u32,
    name: &'static str,
    members: &'static [MockMember],
}

const MOCK_GROUPS: &[MockGroup] = &[
    MockGroup {
        gid: 2001,
        name: "developers",
        members: &[MockMember { username: "alice", uid: 1001 }],
    },
];

// Mock users (per docs/iamfs-mock-spec.md §2)
struct MockUser {
    uid: u32,
    gid: u32,
    username: &'static str,
    shell: &'static str,
}

const MOCK_USERS: &[MockUser] = &[
    MockUser { uid: 1001, gid: 1001, username: "alice", shell: "/bin/bash" },
    MockUser { uid: 1002, gid: 1002, username: "bob",   shell: "/bin/zsh"  },
];

// Dynamic inode formula (per docs/iamfs-fuse-rust-design.md §3.1)
// Class bits 63-62 = 00 for users; bits 60-32 = uid; bits 31-0 = sub-id
fn user_ino(uid: u32, sub: u64) -> u64 {
    (uid as u64) << 32 | sub
}

// Return (uid, sub-id) for any user-class inode; None for static or non-user inodes
fn parse_user_ino(ino: u64) -> Option<(u32, u64)> {
    if ino >> 62 != 0 { return None; }
    let uid = ((ino >> 32) & 0x1FFF_FFFF) as u32;
    if uid > 0 { Some((uid, ino & 0xFFFF_FFFF)) } else { None }
}

// Class bits 63-62 = 01 for groups; bits 60-32 = gid; bits 31-0 = sub-id
fn group_ino(gid: u32, sub: u64) -> u64 {
    (1_u64 << 62) | (gid as u64) << 32 | sub
}

fn parse_group_ino(ino: u64) -> Option<(u32, u64)> {
    if ino >> 62 != 1 { return None; }
    let gid = ((ino >> 32) & 0x1FFF_FFFF) as u32;
    if gid > 0 { Some((gid, ino & 0xFFFF_FFFF)) } else { None }
}

// FNV-1a 31-bit hash with high bit set, used for member symlink sub-IDs
// (per docs/iamfs-fuse-rust-design.md §3.1)
fn member_sub(username: &str) -> u64 {
    let mut h: u32 = 2166136261;
    for b in username.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(16777619);
    }
    ((h & 0x7FFF_FFFF) | 0x8000_0000) as u64
}

fn make_attr(ino: u64, kind: FileType, perm: u16, uid: u32, gid: u32) -> FileAttr {
    make_attr_sz(ino, kind, perm, uid, gid, 0)
}

fn make_attr_sz(ino: u64, kind: FileType, perm: u16, uid: u32, gid: u32, size: u64) -> FileAttr {
    FileAttr {
        ino: INodeNo(ino),
        size,
        blocks: 0,
        atime: UNIX_EPOCH,
        mtime: UNIX_EPOCH,
        ctime: UNIX_EPOCH,
        crtime: UNIX_EPOCH,
        kind,
        perm,
        nlink: 1,
        uid,
        gid,
        rdev: 0,
        flags: 0,
        blksize: 512,
    }
}

fn users_yaml() -> String {
    let mut out = String::new();
    for u in MOCK_USERS {
        out.push_str(&format!("- uid: \"{}\"\n  username: \"{}\"\n  shell: \"{}\"\n", u.uid, u.username, u.shell));
    }
    out
}

fn user_yaml(u: &MockUser) -> String {
    format!("uid: \"{}\"\nusername: \"{}\"\nshell: \"{}\"\n", u.uid, u.username, u.shell)
}

fn static_attr(ino: u64) -> Option<FileAttr> {
    let (kind, perm) = match ino {
        1 | 2 | 3 | 4 | 6 | 7 | 8 | 10 => (FileType::Directory, 0o755),
        5 | 9 => (FileType::RegularFile, 0o444),
        _ => return None,
    };
    let size = match ino {
        5 => users_yaml().len() as u64,
        _ => 0,
    };
    Some(make_attr_sz(ino, kind, perm, 0, 0, size))
}

fn parent_of(ino: u64) -> u64 {
    STATIC_ENTRIES.iter().find(|e| e.2 == ino).map(|e| e.0).unwrap_or(1)
}

struct IamFs;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_ino_encodes_uid_and_sub() {
        assert_eq!(user_ino(1001, 0), 1001_u64 << 32);
        assert_eq!(user_ino(1001, SUB_USERNAME), (1001_u64 << 32) | SUB_USERNAME);
    }

    #[test]
    fn parse_user_ino_round_trips() {
        assert_eq!(parse_user_ino(user_ino(1001, 0)), Some((1001, 0)));
        assert_eq!(parse_user_ino(user_ino(1002, SUB_SHELL)), Some((1002, SUB_SHELL)));
    }

    #[test]
    fn parse_user_ino_rejects_static_inodes() {
        // Static inodes 1-10 have uid bits == 0, so they must not match
        for ino in 1..=10 {
            assert_eq!(parse_user_ino(ino), None, "inode {ino} wrongly identified as user inode");
        }
    }

    #[test]
    fn parse_user_ino_rejects_group_class() {
        // Group inodes have bit 62 set and must not be parsed as user inodes
        let group_ino = (1_u64 << 62) | (2001_u64 << 32);
        assert_eq!(parse_user_ino(group_ino), None);
    }

    #[test]
    fn static_attr_returns_none_for_unknown_inode() {
        assert!(static_attr(99).is_none());
        assert!(static_attr(user_ino(1001, 0)).is_none());
    }

    #[test]
    fn static_attr_directories_are_world_traversable() {
        for ino in [1u64, 2, 3, 4, 6, 7, 8, 10] {
            let attr = static_attr(ino).unwrap();
            assert_eq!(attr.perm, 0o755, "inode {ino} should be 0755");
        }
    }

    #[test]
    fn parent_of_root_returns_itself() {
        assert_eq!(parent_of(1), 1);
    }

    #[test]
    fn parent_of_known_child() {
        assert_eq!(parent_of(3), 2); // users/by-id parent is users
        assert_eq!(parent_of(7), 6); // groups/by-id parent is groups
    }

    #[test]
    fn group_ino_sets_class_bit_62() {
        let ino = group_ino(2001, 0);
        assert_eq!(ino >> 62, 1, "class bits must be 01 for groups");
    }

    #[test]
    fn parse_group_ino_round_trips() {
        assert_eq!(parse_group_ino(group_ino(2001, 0)), Some((2001, 0)));
        assert_eq!(parse_group_ino(group_ino(2001, 3)), Some((2001, 3)));
    }

    #[test]
    fn parse_group_ino_rejects_user_inodes() {
        assert_eq!(parse_group_ino(user_ino(1001, 0)), None);
    }

    #[test]
    fn member_sub_has_high_bit_set() {
        // High bit distinguishes member symlinks from other group sub-IDs (0-4)
        let sub = member_sub("alice");
        assert!(sub & 0x8000_0000 != 0, "member sub-id must have bit 31 set");
    }

    #[test]
    fn member_sub_is_deterministic() {
        assert_eq!(member_sub("alice"), member_sub("alice"));
    }

    #[test]
    fn member_sub_differs_by_name() {
        assert_ne!(member_sub("alice"), member_sub("bob"));
    }

    #[test]
    fn user_attribute_inodes_have_correct_sub_ids() {
        assert_eq!(user_ino(1001, SUB_USERNAME) & 0xFFFF_FFFF, SUB_USERNAME);
        assert_eq!(user_ino(1001, SUB_SHELL) & 0xFFFF_FFFF, SUB_SHELL);
    }
}

impl Filesystem for IamFs {
    fn lookup(&self, _req: &Request, parent: INodeNo, name: &OsStr, reply: ReplyEntry) {
        let name = name.to_str().unwrap_or("");
        if let Some(e) = STATIC_ENTRIES.iter().find(|e| e.0 == parent.0 && e.1 == name) {
            if let Some(a) = static_attr(e.2) {
                return reply.entry(&TTL, &a, Generation(0));
            }
        }
        if parent.0 == INO_USERS_BY_ID {
            if let Ok(uid) = name.parse::<u32>() {
                if let Some(u) = MOCK_USERS.iter().find(|u| u.uid == uid) {
                    return reply.entry(&TTL, &make_attr(user_ino(u.uid, 0), FileType::Directory, 0o500, u.uid, u.gid), Generation(0));
                }
            }
        }
        if parent.0 == INO_USERS_BY_NAME {
            if let Some(u) = MOCK_USERS.iter().find(|u| u.username == name) {
                return reply.entry(&TTL, &make_attr(user_ino(u.uid, SUB_BY_NAME_LINK), FileType::Symlink, 0o777, u.uid, u.gid), Generation(0));
            }
        }
        if parent.0 == INO_GROUPS_BY_ID {
            if let Ok(gid) = name.parse::<u32>() {
                if let Some(g) = MOCK_GROUPS.iter().find(|g| g.gid == gid) {
                    return reply.entry(&TTL, &make_attr(group_ino(g.gid, 0), FileType::Directory, 0o550, 0, g.gid), Generation(0));
                }
            }
        }
        if let Some((gid, 0)) = parse_group_ino(parent.0) {
            if MOCK_GROUPS.iter().any(|g| g.gid == gid) && name == "members" {
                return reply.entry(&TTL, &make_attr(group_ino(gid, SUB_MEMBERS_DIR), FileType::Directory, 0o500, 0, 0), Generation(0));
            }
        }
        if let Some((gid, SUB_MEMBERS_DIR)) = parse_group_ino(parent.0) {
            if let Some(g) = MOCK_GROUPS.iter().find(|g| g.gid == gid) {
                if let Some(m) = g.members.iter().find(|m| m.username == name) {
                    let ino = group_ino(gid, member_sub(m.username));
                    return reply.entry(&TTL, &make_attr(ino, FileType::Symlink, 0o777, 0, 0), Generation(0));
                }
            }
        }
        if let Some((uid, 0)) = parse_user_ino(parent.0) {
            if let Some(u) = MOCK_USERS.iter().find(|u| u.uid == uid) {
                let sub = match name {
                    "username" => Some(SUB_USERNAME),
                    "shell" => Some(SUB_SHELL),
                    "yaml" => Some(SUB_USER_YAML),
                    _ => None,
                };
                if let Some(sub) = sub {
                    let size = if sub == SUB_USER_YAML { user_yaml(u).len() as u64 } else { 0 };
                    return reply.entry(&TTL, &make_attr_sz(user_ino(uid, sub), FileType::RegularFile, 0o400, u.uid, u.gid, size), Generation(0));
                }
            }
        }
        reply.error(Errno::ENOENT);
    }

    fn getattr(&self, _req: &Request, ino: INodeNo, _fh: Option<FileHandle>, reply: ReplyAttr) {
        if let Some(a) = static_attr(ino.0) {
            return reply.attr(&TTL, &a);
        }
        if let Some((gid, sub)) = parse_group_ino(ino.0) {
            if let Some(g) = MOCK_GROUPS.iter().find(|g| g.gid == gid) {
                let is_member_link = g.members.iter().any(|m| member_sub(m.username) == sub);
                let attr = match sub {
                    0 => make_attr(ino.0, FileType::Directory, 0o550, 0, g.gid),
                    SUB_MEMBERS_DIR => make_attr(ino.0, FileType::Directory, 0o500, 0, 0),
                    _ if is_member_link => make_attr(ino.0, FileType::Symlink, 0o777, 0, 0),
                    _ => return reply.error(Errno::ENOENT),
                };
                return reply.attr(&TTL, &attr);
            }
        }
        if let Some((uid, sub)) = parse_user_ino(ino.0) {
            if let Some(u) = MOCK_USERS.iter().find(|u| u.uid == uid) {
                let attr = match sub {
                    0 => make_attr(ino.0, FileType::Directory, 0o500, u.uid, u.gid),
                    SUB_USERNAME | SUB_SHELL => make_attr(ino.0, FileType::RegularFile, 0o400, u.uid, u.gid),
                    SUB_USER_YAML => make_attr_sz(ino.0, FileType::RegularFile, 0o400, u.uid, u.gid, user_yaml(u).len() as u64),
                    SUB_BY_NAME_LINK => make_attr(ino.0, FileType::Symlink, 0o777, u.uid, u.gid),
                    _ => return reply.error(Errno::ENOENT),
                };
                return reply.attr(&TTL, &attr);
            }
        }
        reply.error(Errno::ENOENT);
    }

    fn read(&self, _req: &Request, ino: INodeNo, _fh: FileHandle, offset: u64, size: u32, _flags: OpenFlags, _lock: Option<LockOwner>, reply: ReplyData) {
        let content: Option<String> = if ino.0 == 5 {
            Some(users_yaml())
        } else if let Some((uid, SUB_USER_YAML)) = parse_user_ino(ino.0) {
            MOCK_USERS.iter().find(|u| u.uid == uid).map(user_yaml)
        } else {
            None
        };
        if let Some(c) = content {
            let bytes = c.as_bytes();
            let start = (offset as usize).min(bytes.len());
            let end = (start + size as usize).min(bytes.len());
            return reply.data(&bytes[start..end]);
        }
        reply.error(Errno::ENOENT);
    }

    fn readlink(&self, _req: &Request, ino: INodeNo, reply: ReplyData) {
        if let Some((uid, SUB_BY_NAME_LINK)) = parse_user_ino(ino.0) {
            let target = format!("../by-id/{uid}");
            return reply.data(target.as_bytes());
        }
        if let Some((gid, sub)) = parse_group_ino(ino.0) {
            if let Some(g) = MOCK_GROUPS.iter().find(|g| g.gid == gid) {
                if let Some(m) = g.members.iter().find(|m| member_sub(m.username) == sub) {
                    let target = format!("../../../../users/by-id/{}", m.uid);
                    return reply.data(target.as_bytes());
                }
            }
        }
        reply.error(Errno::ENOENT);
    }

    fn readdir(&self, _req: &Request, ino: INodeNo, _fh: FileHandle, offset: u64, mut reply: ReplyDirectory) {
        let ino = ino.0;
        let Some(_) = static_attr(ino) else {
            reply.error(Errno::ENOENT);
            return;
        };
        let mut entries: Vec<(u64, FileType, &str)> = vec![
            (ino, FileType::Directory, "."),
            (parent_of(ino), FileType::Directory, ".."),
        ];
        for e in STATIC_ENTRIES.iter().filter(|e| e.0 == ino) {
            entries.push((e.2, e.3, e.1));
        }
        for (i, (child_ino, kind, name)) in entries.iter().enumerate().skip(offset as usize) {
            if reply.add(INodeNo(*child_ino), (i + 1) as u64, *kind, name) {
                break;
            }
        }
        reply.ok();
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mountpoint = args.last().expect("usage: iamfs [options] <mountpoint>");

    let mut config = Config::default();
    config.mount_options.push(MountOption::FSName("iamfs".to_string()));

    let mut i = 1;
    while i < args.len() - 1 {
        if args[i] == "-o" && i + 1 < args.len() - 1 {
            i += 1;
            for opt in args[i].split(',') {
                match opt {
                    "allow_other" => config.acl = SessionACL::All,
                    "ro" => config.mount_options.push(MountOption::RO),
                    _ => {}
                }
            }
        }
        i += 1;
    }

    fuser::mount(IamFs, mountpoint, &config).expect("mount failed");
}
