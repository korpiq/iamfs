use fuser::{
    Config, Errno, FileAttr, FileHandle, FileType, Filesystem, Generation, INodeNo, MountOption,
    ReplyAttr, ReplyDirectory, ReplyEntry, Request, SessionACL,
};
use std::ffi::OsStr;
use std::time::{Duration, UNIX_EPOCH};

const TTL: Duration = Duration::from_secs(1);

// (parent_ino, name, child_ino, kind)
// Inode assignments per docs/iamfs-fuse-rust-design.md §3.2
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

fn make_attr(ino: u64, kind: FileType) -> FileAttr {
    FileAttr {
        ino: INodeNo(ino),
        size: 0,
        blocks: 0,
        atime: UNIX_EPOCH,
        mtime: UNIX_EPOCH,
        ctime: UNIX_EPOCH,
        crtime: UNIX_EPOCH,
        kind,
        perm: if kind == FileType::Directory { 0o755 } else { 0o444 },
        nlink: 1,
        uid: 0,
        gid: 0,
        rdev: 0,
        flags: 0,
        blksize: 512,
    }
}

fn static_attr(ino: u64) -> Option<FileAttr> {
    let kind = match ino {
        1 | 2 | 3 | 4 | 6 | 7 | 8 | 10 => FileType::Directory,
        5 | 9 => FileType::RegularFile,
        _ => return None,
    };
    Some(make_attr(ino, kind))
}

fn parent_of(ino: u64) -> u64 {
    STATIC_ENTRIES.iter().find(|e| e.2 == ino).map(|e| e.0).unwrap_or(1)
}

struct IamFs;

impl Filesystem for IamFs {
    fn lookup(&self, _req: &Request, parent: INodeNo, name: &OsStr, reply: ReplyEntry) {
        let name = name.to_str().unwrap_or("");
        match STATIC_ENTRIES.iter().find(|e| e.0 == parent.0 && e.1 == name) {
            Some(e) => reply.entry(&TTL, &make_attr(e.2, e.3), Generation(0)),
            None => reply.error(Errno::ENOENT),
        }
    }

    fn getattr(&self, _req: &Request, ino: INodeNo, _fh: Option<FileHandle>, reply: ReplyAttr) {
        match static_attr(ino.0) {
            Some(a) => reply.attr(&TTL, &a),
            None => reply.error(Errno::ENOENT),
        }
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
