use fuser::{
    Config, Errno, FileAttr, FileHandle, FileType, Filesystem, Generation, INodeNo, MountOption,
    ReplyAttr, ReplyDirectory, ReplyEntry, Request, SessionACL,
};
use std::ffi::OsStr;
use std::time::{Duration, UNIX_EPOCH};

const TTL: Duration = Duration::from_secs(1);

// Static inode table (per docs/iamfs-fuse-rust-design.md §3.2)
const INO_USERS_BY_ID: u64 = 3;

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

// Mock users (per docs/iamfs-mock-spec.md §2)
struct MockUser {
    uid: u32,
    gid: u32,
}

const MOCK_USERS: &[MockUser] = &[
    MockUser { uid: 1001, gid: 1001 },
    MockUser { uid: 1002, gid: 1002 },
];

// Dynamic inode formula (per docs/iamfs-fuse-rust-design.md §3.1)
// Bits 62-32: uid, bits 31-0: sub-id (0 = the directory itself)
fn user_dir_ino(uid: u32) -> u64 {
    (uid as u64) << 32
}

// If ino is a user directory inode, return the uid; otherwise None
fn user_dir_uid(ino: u64) -> Option<u32> {
    let uid = ((ino >> 32) & 0x1FFF_FFFF) as u32;
    let sub = ino & 0xFFFF_FFFF;
    if uid > 0 && sub == 0 { Some(uid) } else { None }
}

fn make_attr(ino: u64, kind: FileType, perm: u16, uid: u32, gid: u32) -> FileAttr {
    FileAttr {
        ino: INodeNo(ino),
        size: 0,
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

fn static_attr(ino: u64) -> Option<FileAttr> {
    let (kind, perm) = match ino {
        1 | 2 | 3 | 4 | 6 | 7 | 8 | 10 => (FileType::Directory, 0o755),
        5 | 9 => (FileType::RegularFile, 0o444),
        _ => return None,
    };
    Some(make_attr(ino, kind, perm, 0, 0))
}

fn parent_of(ino: u64) -> u64 {
    STATIC_ENTRIES.iter().find(|e| e.2 == ino).map(|e| e.0).unwrap_or(1)
}

struct IamFs;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_dir_ino_encodes_uid_in_upper_32_bits() {
        assert_eq!(user_dir_ino(1001), 1001_u64 << 32);
    }

    #[test]
    fn user_dir_uid_round_trips() {
        assert_eq!(user_dir_uid(user_dir_ino(1001)), Some(1001));
        assert_eq!(user_dir_uid(user_dir_ino(1002)), Some(1002));
    }

    #[test]
    fn user_dir_uid_rejects_static_inodes() {
        // Static inodes 1-10 must not be misidentified as user directories
        for ino in 1..=10 {
            assert_eq!(user_dir_uid(ino), None, "inode {ino} wrongly identified as user dir");
        }
    }

    #[test]
    fn user_dir_uid_rejects_non_zero_sub_id() {
        // An inode with uid=1001 but sub-id=1 is a user attribute file, not the directory
        let attr_file_ino = user_dir_ino(1001) | 1;
        assert_eq!(user_dir_uid(attr_file_ino), None);
    }

    #[test]
    fn static_attr_returns_none_for_unknown_inode() {
        assert!(static_attr(99).is_none());
        assert!(static_attr(user_dir_ino(1001)).is_none());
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
}

impl Filesystem for IamFs {
    fn lookup(&self, _req: &Request, parent: INodeNo, name: &OsStr, reply: ReplyEntry) {
        let name = name.to_str().unwrap_or("");
        if let Some(e) = STATIC_ENTRIES.iter().find(|e| e.0 == parent.0 && e.1 == name) {
            let perm = if e.3 == FileType::Directory { 0o755 } else { 0o444 };
            return reply.entry(&TTL, &make_attr(e.2, e.3, perm, 0, 0), Generation(0));
        }
        if parent.0 == INO_USERS_BY_ID {
            if let Ok(uid) = name.parse::<u32>() {
                if let Some(u) = MOCK_USERS.iter().find(|u| u.uid == uid) {
                    return reply.entry(&TTL, &make_attr(user_dir_ino(u.uid), FileType::Directory, 0o500, u.uid, u.gid), Generation(0));
                }
            }
        }
        reply.error(Errno::ENOENT);
    }

    fn getattr(&self, _req: &Request, ino: INodeNo, _fh: Option<FileHandle>, reply: ReplyAttr) {
        if let Some(a) = static_attr(ino.0) {
            return reply.attr(&TTL, &a);
        }
        if let Some(uid) = user_dir_uid(ino.0) {
            if let Some(u) = MOCK_USERS.iter().find(|u| u.uid == uid) {
                return reply.attr(&TTL, &make_attr(ino.0, FileType::Directory, 0o500, u.uid, u.gid));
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
