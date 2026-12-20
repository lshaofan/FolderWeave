use super::*;
use std::fs;
use tempfile::TempDir;

fn sandbox() -> (TempDir, Dir) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = Dir::open_ambient_dir(tmp.path(), cap_std::ambient_authority()).unwrap();
    (tmp, dir)
}

#[test]
fn metadata_access_is_limited_to_one_real_child() {
    let (tmp, dir) = sandbox();
    fs::create_dir(tmp.path().join("refs")).unwrap();
    fs::write(tmp.path().join("refs/main"), "123").unwrap();
    let refs = open_dir(&dir, OsStr::new("refs")).unwrap();
    assert_eq!(read_file(&refs, OsStr::new("main"), 3).unwrap(), b"123");
    assert_eq!(
        read_file(&refs, OsStr::new("absent"), 3)
            .unwrap_err()
            .kind(),
        io::ErrorKind::NotFound
    );
    assert!(read_file(&refs, OsStr::new("main"), 2).is_err());
    for path in ["..", ".", "", "refs/main", "refs"] {
        assert_ne!(
            read_file(&dir, OsStr::new(path), 3).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink("refs", tmp.path().join("link")).unwrap();
        symlink("refs/main", tmp.path().join("index")).unwrap();
        assert!(open_dir(&dir, OsStr::new("link")).is_err());
        assert_ne!(
            read_file(&dir, OsStr::new("index"), 3).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
    }
}

fn status(snapshot: &Snapshot, dir: &Dir, path: &str) -> Status {
    let path = Path::new(path);
    snapshot.status(dir, path.file_name().unwrap(), path, false)
}

#[test]
fn unborn_branch_does_not_need_an_index_and_invalid_head_is_never_opened() {
    let (tmp, dir) = sandbox();
    fs::write(tmp.path().join("HEAD"), "ref: refs/heads/topic/中文\n").unwrap();
    let view = Snapshot::read(&dir, &dir).unwrap();
    assert_eq!(view.branch.as_deref(), Some("topic/中文"));
    assert_eq!(status(&view, &dir, "draft"), Status::Untracked);
    for bad in [
        "ref: refs/heads/../outside",
        "ref: refs/heads/a\\b",
        "ref: refs/heads/ab\nc",
        "detached",
    ] {
        fs::write(tmp.path().join("HEAD"), bad).unwrap();
        assert!(Snapshot::read(&dir, &dir).is_none());
    }
}

use sha1::{Digest, Sha1};

fn single_index(path: &str, version: u32, flags: u16) -> Vec<u8> {
    let mut bytes = b"DIRC".to_vec();
    bytes.extend(version.to_be_bytes());
    bytes.extend(1u32.to_be_bytes());
    bytes.extend([0; 24]);
    bytes.extend(0o100644u32.to_be_bytes());
    bytes.extend([0; 12]);
    bytes.extend(Sha1::digest(b"blob 3\0abc"));
    bytes.extend((path.len() as u16 | flags).to_be_bytes());
    bytes.extend(path.as_bytes());
    bytes.push(0);
    while !(bytes.len() - 12).is_multiple_of(8) {
        bytes.push(0);
    }
    bytes.extend(Sha1::digest(&bytes));
    bytes
}

#[test]
fn staged_entries_are_visible_but_uncertain_indexes_never_hide_files() {
    let (tmp, dir) = sandbox();
    fs::write(tmp.path().join("HEAD"), "ref: refs/heads/main\n").unwrap();
    let path = tmp.path().join("index");
    for version in [2, 3] {
        fs::write(&path, single_index("abc/file", version, 0)).unwrap();
        let view = Snapshot::read(&dir, &dir).unwrap();
        assert_eq!(status(&view, &dir, "abc/file"), Status::Added);
        assert_eq!(status(&view, &dir, "abc/new"), Status::Untracked);
        assert!(!view.is_untracked(Path::new("abc"), true));
        assert!(view.is_untracked(Path::new("ab"), true));
    }
    let mut split = single_index("abc/file", 2, 0);
    split.truncate(split.len() - 20);
    split.extend(b"link\0\0\0\0");
    split.extend(Sha1::digest(&split));
    let mut corrupt = single_index("abc/file", 2, 0);
    corrupt[33] ^= 1;
    for damaged in [
        corrupt,
        split,
        single_index("abc/file", 4, 0),
        single_index("abc/file", 2, 0x1000),
        b"DIRC".to_vec(),
    ] {
        fs::write(&path, damaged).unwrap();
        let view = Snapshot::read(&dir, &dir).unwrap();
        assert_eq!(status(&view, &dir, "abc/file"), Status::Unknown);
        assert!(!view.is_untracked(Path::new("abc/new"), false));
    }
}

#[path = "../../tests/support/mod.rs"]
mod support;

#[test]
fn detached_and_packed_heads_compare_tree_index_and_worktree() {
    let tmp = tempfile::tempdir().unwrap();
    let fixture = support::RepositoryFixture::create(tmp.path()).unwrap();
    let common_path = fixture.main.join(".git");
    let branch = common_path.join("refs/heads/review/a07");
    let id = fs::read_to_string(&branch).unwrap();
    fs::remove_file(branch).unwrap();
    fs::write(
        common_path.join("packed-refs"),
        format!(
            "# pack-refs with: peeled\n{} refs/heads/review/a07\n",
            id.trim()
        ),
    )
    .unwrap();
    let open = |path: &Path| Dir::open_ambient_dir(path, cap_std::ambient_authority()).unwrap();
    let common = open(&common_path);
    let admin = open(&fixture.linked_admin);
    let root = open(&fixture.linked);
    for branch in [Some("review/a07"), None] {
        if branch.is_none() {
            fs::write(fixture.linked_admin.join("HEAD"), &id).unwrap();
        }
        let view = Snapshot::read(&admin, &common).unwrap();
        assert_eq!(view.branch.as_deref(), branch);
        assert_eq!(status(&view, &root, "clean.txt"), Status::Clean);
        assert_eq!(status(&view, &root, "modified.txt"), Status::Modified);
        assert_eq!(status(&view, &root, "added.txt"), Status::Added);
        assert_eq!(status(&view, &root, "untracked.txt"), Status::Untracked);
    }
    let object = common_path
        .join("objects")
        .join(&id[..2])
        .join(&id.trim()[2..]);
    fs::write(object, b"corrupt").unwrap();
    let view = Snapshot::read(&admin, &common).unwrap();
    assert_eq!(status(&view, &root, "clean.txt"), Status::Unknown);
    assert_eq!(status(&view, &root, "modified.txt"), Status::Modified);
    assert_eq!(status(&view, &root, "added.txt"), Status::Unknown);
}

#[test]
fn file_replaced_by_directory_is_not_clean_and_submodule_state_is_not_implied() {
    let (tmp, dir) = sandbox();
    fs::write(tmp.path().join("HEAD"), "ref: refs/heads/main\n").unwrap();
    fs::create_dir(tmp.path().join("item")).unwrap();
    for mode in [0o100644u32, 0o160000] {
        let mut index = single_index("item", 2, 0);
        index.truncate(index.len() - 20);
        index[36..40].copy_from_slice(&mode.to_be_bytes());
        index.extend(Sha1::digest(&index));
        fs::write(tmp.path().join("index"), index).unwrap();
        let snapshot = Snapshot::read(&dir, &dir).unwrap();
        assert!(!snapshot.is_untracked(Path::new("item"), true));
        assert_eq!(
            snapshot.status(&dir, OsStr::new("item"), Path::new("item"), true),
            Status::Unknown
        );
    }
}

fn packed_repository(root: &Path) -> (std::path::PathBuf, std::path::PathBuf) {
    use flate2::{write::ZlibEncoder, Compression, Crc};
    use std::io::Write;
    let mut pack = b"PACK".to_vec();
    pack.extend(2u32.to_be_bytes());
    pack.extend(3u32.to_be_bytes());
    let mut offsets = std::collections::BTreeMap::<ObjectId, _>::new();
    let mut append = |kind: &str, typ: u8, bytes: &[u8]| {
        let id: ObjectId = Sha1::new()
            .chain_update(format!("{kind} {}\0", bytes.len()))
            .chain_update(bytes)
            .finalize()
            .into();
        let offset = pack.len();
        assert!((16..2048).contains(&bytes.len()) || bytes.len() == 3);
        let first = typ << 4 | (bytes.len() as u8 & 15);
        if bytes.len() < 16 {
            pack.push(first);
        } else {
            pack.extend([first | 128, (bytes.len() >> 4) as u8]);
        }
        let mut z = ZlibEncoder::new(&mut pack, Compression::default());
        z.write_all(bytes).unwrap();
        z.finish().unwrap();
        let mut crc = Crc::new();
        crc.update(&pack[offset..]);
        offsets.insert(id, (crc.sum(), offset as u32));
        sha1::digest::Output::<Sha1>::from(id)
    };
    let blob = append("blob", 3, b"abc");
    let mut entry = b"100644 file\0".to_vec();
    entry.extend(blob);
    let tree = append("tree", 2, &entry);
    let message = format!(
        "tree {tree:x}\nauthor Test <test@example.invalid> 1 +0000\n\
         committer Test <test@example.invalid> 1 +0000\n\nfixture\n"
    );
    let commit = append("commit", 1, message.as_bytes());
    let hash = Sha1::digest(&pack);
    pack.extend(hash);
    let mut idx = b"\xfftOc".to_vec();
    idx.extend(2u32.to_be_bytes());
    for byte in 0..=255u8 {
        idx.extend((offsets.keys().filter(|k| k[0] <= byte).count() as u32).to_be_bytes());
    }
    for key in offsets.keys() {
        idx.extend(key);
    }
    for (crc, _) in offsets.values() {
        idx.extend(crc.to_be_bytes());
    }
    for (_, offset) in offsets.values() {
        idx.extend(offset.to_be_bytes());
    }
    idx.extend(hash);
    idx.extend(Sha1::digest(&idx));
    let objects = root.join("objects/pack");
    fs::create_dir_all(&objects).unwrap();
    let base = objects.join(format!("pack-{hash:x}"));
    fs::write(base.with_extension("idx"), idx).unwrap();
    fs::write(base.with_extension("pack"), pack).unwrap();
    fs::write(root.join("HEAD"), format!("{commit:x}\n")).unwrap();
    fs::write(root.join("index"), single_index("file", 2, 0)).unwrap();
    fs::write(root.join("file"), b"abc").unwrap();
    (base.with_extension("pack"), base.with_extension("idx"))
}

#[test]
fn packed_objects_are_read_by_id_and_truncation_is_not_clean() {
    let (tmp, dir) = sandbox();
    let (pack, idx) = packed_repository(tmp.path());
    let check = || status(&Snapshot::read(&dir, &dir).unwrap(), &dir, "file");
    assert_eq!(check(), Status::Clean);
    for path in [&pack, &idx] {
        let original = fs::read(path).unwrap();
        fs::write(path, &original[..original.len() - 1]).unwrap();
        assert_eq!(check(), Status::Unknown);
        fs::write(path, &original).unwrap();
        assert_eq!(check(), Status::Clean);
    }
}

#[cfg(unix)]
#[test]
fn changed_executable_bit_cannot_be_called_clean_without_core_filemode() {
    use std::os::unix::fs::PermissionsExt;
    let (tmp, dir) = sandbox();
    packed_repository(tmp.path());
    let file = tmp.path().join("file");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
    let snapshot = Snapshot::read(&dir, &dir).unwrap();
    assert_eq!(status(&snapshot, &dir, "file"), Status::Clean);
    fs::set_permissions(&file, fs::Permissions::from_mode(0o744)).unwrap();
    assert_eq!(status(&snapshot, &dir, "file"), Status::Unknown);
    fs::write(file, b"xyz").unwrap();
    assert_eq!(status(&snapshot, &dir, "file"), Status::Modified);
}

#[test]
fn index_pointing_at_a_different_commit_is_not_trusted() {
    let (tmp, dir) = sandbox();
    let (_, idx) = packed_repository(tmp.path());
    let head = fs::read_to_string(tmp.path().join("HEAD")).unwrap();
    let mut index = fs::read(&idx).unwrap();
    let ids = &mut index[1032..1032 + 3 * 20];
    let commit = ids
        .as_chunks_mut::<20>()
        .0
        .iter_mut()
        .find(|id| {
            let id = **id;
            format!("{:x}", sha1::digest::Output::<Sha1>::from(id)) == head.trim()
        })
        .unwrap();
    commit[19] ^= 1;
    let changed = *commit;
    fs::write(
        tmp.path().join("HEAD"),
        format!("{:x}\n", sha1::digest::Output::<Sha1>::from(changed)),
    )
    .unwrap();
    index.truncate(index.len() - 20);
    index.extend(Sha1::digest(&index));
    fs::write(idx, index).unwrap();
    let snapshot = Snapshot::read(&dir, &dir).unwrap();
    assert_eq!(status(&snapshot, &dir, "file"), Status::Unknown);
}

#[test]
fn ignored_case_alias_of_a_tracked_file_stays_visible() {
    let tmp = tempfile::tempdir().unwrap();
    let fixture = support::RepositoryFixture::create(tmp.path()).unwrap();
    let root = fixture.main;
    fs::rename(root.join("clean.txt"), root.join("intermediate")).unwrap();
    fs::rename(root.join("intermediate"), root.join("CLEAN.txt")).unwrap();
    fs::write(root.join("CLEAN.txt"), b"changed").unwrap();
    fs::write(root.join(".gitignore"), "CLEAN.txt\nomit.tmp\n").unwrap();
    let (_, page) = crate::browser::Browser::open(&root).unwrap();
    let alias = page.entries.iter().find(|e| e.name == "CLEAN.txt");
    assert_eq!(alias.and_then(|e| e.git_status), Some(Status::Unknown));
    assert!(!page.entries.iter().any(|e| e.name == "omit.tmp"));
}

#[test]
fn decomposed_and_case_variant_paths_preserve_tracked_files_and_parent_directories() {
    let (tmp, dir) = sandbox();
    fs::write(tmp.path().join("HEAD"), "ref: refs/heads/main\n").unwrap();
    let original = "Café/Ångström.txt";
    fs::write(tmp.path().join("index"), single_index(original, 2, 0)).unwrap();
    let view = Snapshot::read(&dir, &dir).unwrap();
    for name in [
        "Cafe\u{301}/A\u{30a}ngstro\u{308}m.txt",
        "CAFÉ/ÅNGSTRÖM.TXT",
        "cafe\u{301}/ångström.txt",
    ] {
        let path = Path::new(name);
        assert_eq!(status(&view, &dir, name), Status::Unknown);
        assert!(!view.is_untracked(path, false));
        let parent = path.parent().unwrap();
        assert!(!view.is_untracked(parent, true));
        assert_eq!(
            view.status(&dir, parent.file_name().unwrap(), parent, true),
            Status::Unknown
        );
    }
    assert_eq!(status(&view, &dir, original), Status::Added);
    assert!(view.is_untracked(Path::new("Café-other"), true));
    assert!(view.is_untracked(Path::new("Cafe\u{301}/new.txt"), false));
}
