//! 只解析当前引用及当前目录的松散对象，不读取历史、替代对象库或配置。
use super::{branch_name, open_dir, read_file, Dir, Entries, Entry, ObjectId, OsStr};
use flate2::read::ZlibDecoder;
use sha1::{Digest, Sha1};
use std::io::{self, Read};

pub(super) enum Head {
    Unborn,
    Commit(ObjectId),
    Unavailable,
}

fn oid(hex: &[u8]) -> Option<ObjectId> {
    if hex.len() != 40 || !hex.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let mut id = [0u8; 20];
    for (byte, pair) in id.iter_mut().zip(hex.as_chunks::<2>().0) {
        *byte = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    (id != [0; 20]).then_some(id)
}

pub(super) fn read(admin: &Dir, common: &Dir) -> Option<(Option<String>, Head)> {
    let bytes = read_file(admin, OsStr::new("HEAD"), 4096).ok()?;
    let head = std::str::from_utf8(&bytes)
        .ok()?
        .trim_end_matches(['\r', '\n']);
    if let Some(id) = oid(head.as_bytes()) {
        return Some((None, Head::Commit(id)));
    }
    let branch = branch_name(head)?;
    let reference = format!("refs/heads/{branch}");
    let target = match loose_ref(common, &reference) {
        Ok(bytes) => oid(bytes.trim_ascii_end()).map(Head::Commit),
        Err(e) if e.kind() == io::ErrorKind::NotFound => packed_ref(common, &reference),
        Err(_) => None,
    };
    Some((Some(branch.to_owned()), target.unwrap_or(Head::Unavailable)))
}

fn loose_ref(common: &Dir, reference: &str) -> io::Result<Vec<u8>> {
    let mut dir = common.try_clone()?;
    let (parent, name) = reference
        .rsplit_once('/')
        .ok_or(io::ErrorKind::InvalidInput)?;
    for part in parent.split('/') {
        dir = open_dir(&dir, OsStr::new(part))?;
    }
    read_file(&dir, OsStr::new(name), 256)
}

fn packed_ref(common: &Dir, reference: &str) -> Option<Head> {
    let bytes = match read_file(common, OsStr::new("packed-refs"), 4 << 20) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Some(Head::Unborn),
        other => other.ok()?,
    };
    let mut found = None;
    for line in bytes.split(|b| *b == b'\n') {
        if line.is_empty() || line.starts_with(b"#") || line.starts_with(b"^") {
            continue;
        }
        let (hex, rest) = line.split_at_checked(40)?;
        let name = rest.strip_prefix(b" ")?;
        let id = oid(hex)?;
        if name == reference.as_bytes() && found.replace(id).is_some() {
            return None;
        }
    }
    Some(found.map_or(Head::Unborn, Head::Commit))
}

impl Head {
    pub(super) fn tree(&self, common: &Dir, parent: &[u8]) -> Option<Entries> {
        let id = match self {
            Head::Unborn => return Some(Entries::new()),
            Head::Unavailable => return None,
            Head::Commit(id) => id,
        };
        let objects = open_dir(common, OsStr::new("objects")).ok()?;
        let mut budget = 8 << 20;
        let commit = object(&objects, id, "commit", &mut budget)?;
        let first = commit.split(|b| *b == b'\n').next()?;
        let top = oid(first.strip_prefix(b"tree ")?)?;
        let mut tree = read_tree(&objects, &top, &mut budget)?;
        for part in parent.split(|b| *b == b'/').filter(|s| !s.is_empty()) {
            let Some(child) = tree.get(part) else {
                return Some(Entries::new());
            };
            if child.mode != 0o40000 {
                return Some(Entries::new());
            }
            tree = read_tree(&objects, &child.id, &mut budget)?;
        }
        Some(tree)
    }
}

fn object(objects: &Dir, id: &ObjectId, kind: &str, budget: &mut usize) -> Option<Vec<u8>> {
    let hex = format!("{:x}", sha1::digest::Output::<Sha1>::from(*id));
    let loose = open_dir(objects, OsStr::new(&hex[..2]))
        .and_then(|fanout| read_file(&fanout, OsStr::new(&hex[2..]), *budget));
    let bytes = match loose {
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            return super::pack::read(objects, id, kind, budget)
        }
        other => other.ok()?,
    };
    let mut decoded = Vec::new();
    let mut zlib = ZlibDecoder::new(bytes.as_slice());
    zlib.by_ref()
        .take(*budget as u64 + 1)
        .read_to_end(&mut decoded)
        .ok()?;
    *budget = budget.checked_sub(decoded.len().max(bytes.len()))?;
    if zlib.total_in() != bytes.len() as u64 || Sha1::digest(&decoded)[..] != *id {
        return None;
    }
    let header = decoded.iter().position(|b| *b == 0)?;
    let expected = format!("{kind} {}", decoded.len() - header - 1);
    if decoded[..header] != *expected.as_bytes() {
        return None;
    }
    decoded.drain(..=header);
    Some(decoded)
}

fn read_tree(objects: &Dir, id: &ObjectId, budget: &mut usize) -> Option<Entries> {
    let bytes = object(objects, id, "tree", budget)?;
    let mut input = bytes.as_slice();
    let mut entries = Entries::new();
    while !input.is_empty() {
        let len = input.iter().position(|b| *b == 0)?;
        let header = input.split_off(..=len)?;
        let space = header.iter().position(|b| *b == b' ')?;
        let mode = match &header[..space] {
            b"100644" => 0o100644,
            b"100755" => 0o100755,
            b"40000" => 0o40000,
            b"120000" => 0o120000,
            b"160000" => 0o160000,
            _ => return None,
        };
        let name = &header[space + 1..len];
        let id = input.split_off(..20)?.try_into().ok()?;
        if name.is_empty()
            || name.contains(&b'/')
            || id == [0; 20]
            || entries.insert(name.to_vec(), Entry { mode, id }).is_some()
        {
            return None;
        }
    }
    Some(entries)
}
