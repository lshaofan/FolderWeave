use super::{read_file, Dir, Entries, Entry, OsStr};
use sha1::{Digest, Sha1};
use std::io;

pub(super) fn read(admin: &Dir, unborn: bool) -> Option<Entries> {
    let bytes = match read_file(admin, OsStr::new("index"), 16 << 20) {
        Err(e) if unborn && e.kind() == io::ErrorKind::NotFound => return Some(Entries::new()),
        other => other.ok()?,
    };
    let (data, checksum) = bytes.split_at_checked(bytes.len().checked_sub(20)?)?;
    if Sha1::digest(data)[..] != *checksum {
        return None;
    }
    let mut input = data.strip_prefix(b"DIRC")?;
    let version = u32::from_be_bytes(input.split_off(..4)?.try_into().ok()?);
    if !matches!(version, 2 | 3) {
        return None;
    }
    let count = u32::from_be_bytes(input.split_off(..4)?.try_into().ok()?);
    let mut entries = Entries::new();
    for _ in 0..count {
        let start = input.len();
        let header = input.split_off(..62)?;
        let mode = u32::from_be_bytes(header[24..28].try_into().ok()?);
        let id = header[40..60].try_into().ok()?;
        let flags = u16::from_be_bytes(header[60..62].try_into().ok()?);
        // 未解决冲突、稀疏检出和意向添加不能按普通条目比较。
        if flags & 0x7000 != 0 || id == [0; 20] {
            return None;
        }
        let len = input.iter().position(|b| *b == 0)?;
        let name = &input[..len];
        if len.min(0xfff) != (flags & 0xfff) as usize
            || name
                .split(|b| *b == b'/')
                .any(|s| s.is_empty() || s == b"." || s == b"..")
            || entries
                .last_key_value()
                .is_some_and(|(last, _)| last.as_slice() >= name)
        {
            return None;
        }
        entries.insert(name.to_owned(), Entry { mode, id });
        input = &input[len..];
        let padding = 8 - (start - input.len()) % 8;
        if input.split_off(..padding)?.iter().any(|b| *b != 0) {
            return None;
        }
    }
    // 大写开头的扩展可跳过。split index 等必读扩展必须降级。
    while !input.is_empty() {
        let signature = input.split_off(..4)?;
        if !signature[0].is_ascii_uppercase() {
            return None;
        }
        let len = u32::from_be_bytes(input.split_off(..4)?.try_into().ok()?);
        input = input.get(len as usize..)?;
    }
    Some(entries)
}
