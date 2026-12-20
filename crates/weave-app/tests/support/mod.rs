use flate2::{write::ZlibEncoder, Compression};
use sha1::{Digest, Sha1};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

pub const MAIN_BRANCH: &str = "main";
pub const LINKED_BRANCH: &str = "review/a07";
pub const LINKED_ADDED: &str = "linked-only.txt";
const CLEAN: &[u8] = b"clean contents\n";
const ORIGINAL: &[u8] = b"original text\n";
const MODIFIED: &[u8] = b"modified text\n";
const ADDED: &[u8] = b"staged addition\n";
const ROOT_IGNORE: &str = "*.tmp\n!keep.tmp\n";
const NESTED_IGNORE: &str = "*.cache\n!keep.cache\n";
const INFO_EXCLUDE: &str = "excluded.log\n";

pub struct RepositoryFixture {
    pub main: PathBuf,
    pub linked: PathBuf,
    pub linked_admin: PathBuf,
}

impl RepositoryFixture {
    /// `base` 必须是隔离合成目录，已存在的同名仓库会报错。
    pub fn create(base: &Path) -> io::Result<Self> {
        let base = base.canonicalize()?;
        let main = base.join("普通仓库");
        let linked = base.join("链接工作树");
        fs::create_dir(&main)?;
        fs::create_dir(&linked)?;
        let common = main.join(".git");
        let linked_admin = common.join("worktrees/a07");
        for dir in [
            "objects",
            "refs/heads/review",
            "refs/tags",
            "info",
            "worktrees/a07",
        ] {
            fs::create_dir_all(common.join(dir))?;
        }
        fs::write(
            common.join("config"),
            "[core]\n\trepositoryformatversion = 0\n\tbare = false\n",
        )?;
        fs::write(common.join("info/exclude"), INFO_EXCLUDE)?;

        let clean = write_object(&common, "blob", CLEAN)?;
        let modified = write_object(&common, "blob", ORIGINAL)?;
        let added = write_object(&common, "blob", ADDED)?;
        let notes = write_object(&common, "tree", &tree_entry("fixed.txt", clean))?;
        let tree = write_object(
            &common,
            "tree",
            &[
                tree_entry("clean.txt", clean),
                tree_entry("modified.txt", modified),
                directory_entry("notes", notes),
            ]
            .concat(),
        )?;
        let commit = write_object(
            &common,
            "commit",
            format!(
                "tree {}\nauthor Example <fixture@example.invalid> 1710000000 +0000\n\
                 committer Example <fixture@example.invalid> 1710000000 +0000\n\n合成样例\n",
                hex(&tree)
            )
            .as_bytes(),
        )?;
        for (branch, git_dir) in [(MAIN_BRANCH, &common), (LINKED_BRANCH, &linked_admin)] {
            fs::write(
                common.join("refs/heads").join(branch),
                format!("{}\n", hex(&commit)),
            )?;
            fs::write(git_dir.join("HEAD"), format!("ref: refs/heads/{branch}\n"))?;
            let mut staged = vec![
                ("added.txt", added, ADDED.len() as u32),
                ("clean.txt", clean, CLEAN.len() as u32),
                ("modified.txt", modified, ORIGINAL.len() as u32),
                ("notes/fixed.txt", clean, CLEAN.len() as u32),
            ];
            if branch == LINKED_BRANCH {
                staged.push((LINKED_ADDED, added, ADDED.len() as u32));
                staged.sort_unstable_by_key(|(name, _, _)| *name);
            }
            fs::write(git_dir.join("index"), index(&staged))?;
        }
        fs::write(linked_admin.join("commondir"), "../..\n")?;
        fs::write(
            linked_admin.join("gitdir"),
            format!("{}\n", linked.join(".git").display()),
        )?;
        fs::write(
            linked.join(".git"),
            format!("gitdir: {}\n", linked_admin.display()),
        )?;

        for worktree in [&main, &linked] {
            fs::create_dir(worktree.join("notes"))?;
            for (name, contents) in [
                ("added.txt", ADDED),
                ("clean.txt", CLEAN),
                ("modified.txt", MODIFIED),
                ("untracked.txt", b"untracked contents\n".as_slice()),
                (".gitignore", ROOT_IGNORE.as_bytes()),
                ("omit.tmp", b"ignored by root\n".as_slice()),
                ("keep.tmp", b"restored by root\n".as_slice()),
                ("excluded.log", b"ignored by info/exclude\n".as_slice()),
                ("notes/.gitignore", NESTED_IGNORE.as_bytes()),
                ("notes/deep.tmp", b"inherits ignore\n".as_slice()),
                ("notes/fixed.txt", CLEAN),
                ("notes/omit.cache", b"ignored by nested rule\n".as_slice()),
                ("notes/keep.cache", b"restored by nested rule\n".as_slice()),
            ] {
                fs::write(worktree.join(name), contents)?;
            }
        }
        fs::write(linked.join(LINKED_ADDED), ADDED)?;

        Ok(Self {
            main,
            linked,
            linked_admin,
        })
    }
}

type ObjectId = [u8; 20];

fn hex(id: &ObjectId) -> String {
    format!("{:x}", sha1::digest::Output::<Sha1>::from(*id))
}

fn write_object(git: &Path, kind: &str, body: &[u8]) -> io::Result<ObjectId> {
    let mut object = format!("{kind} {}\0", body.len()).into_bytes();
    object.extend_from_slice(body);
    let id = Sha1::digest(&object);
    let name = format!("{id:x}");
    let dir = git.join("objects").join(&name[..2]);
    fs::create_dir_all(&dir)?;
    let mut encoder = ZlibEncoder::new(
        fs::File::create(dir.join(&name[2..]))?,
        Compression::default(),
    );
    encoder.write_all(&object)?;
    encoder.finish()?;
    Ok(id.into())
}

fn tree_entry(name: &str, id: ObjectId) -> Vec<u8> {
    encode_tree_entry("100644", name, id)
}

fn directory_entry(name: &str, id: ObjectId) -> Vec<u8> {
    encode_tree_entry("40000", name, id)
}

fn encode_tree_entry(mode: &str, name: &str, id: ObjectId) -> Vec<u8> {
    let mut entry = format!("{mode} {name}\0").into_bytes();
    entry.extend_from_slice(&id);
    entry
}

fn index(entries: &[(&str, ObjectId, u32)]) -> Vec<u8> {
    let mut out = b"DIRC".to_vec();
    out.extend_from_slice(&2u32.to_be_bytes());
    out.extend_from_slice(&(entries.len() as u32).to_be_bytes());
    for (name, id, size) in entries {
        let start = out.len();
        // 统计字段留零，使比较依据是文件内容，避免依赖试验机的时钟和身份。
        for word in [0, 0, 0, 0, 0, 0, 0o100644, 0, 0, *size] {
            out.extend_from_slice(&word.to_be_bytes());
        }
        out.extend_from_slice(id);
        out.extend_from_slice(&(name.len() as u16).to_be_bytes());
        out.extend_from_slice(name.as_bytes());
        out.push(0);
        let padded_len = (out.len() - start).next_multiple_of(8);
        out.resize(start + padded_len, 0);
    }
    let checksum = Sha1::digest(&out);
    out.extend_from_slice(&checksum);
    out
}
