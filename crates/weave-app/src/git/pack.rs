//! 仅按 SHA-1 查询 v2 索引和非差量对象。既不展开整个 pack，也不解析替代库。
use super::{open_dir, open_file, Dir, ObjectId, OsStr};
use cap_std::fs::File;
use flate2::read::ZlibDecoder;
use sha1::{Digest, Sha1};
use std::io::{Read, Seek, SeekFrom};

pub(super) fn read(
    objects: &Dir,
    id: &ObjectId,
    kind: &str,
    budget: &mut usize,
) -> Option<Vec<u8>> {
    let dir = open_dir(objects, OsStr::new("pack")).ok()?;
    for item in dir.entries().ok()?.take(256) {
        let name = item.ok()?.file_name();
        let Some(hex) = name
            .to_str()
            .and_then(|s| s.strip_prefix("pack-"))
            .and_then(|s| s.strip_suffix(".idx"))
        else {
            continue;
        };
        if hex.len() != 40 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        // 每个候选索引需读扇出表及至多 32 次二分查询，限制碎片化仓库的随机读取。
        *budget = budget.checked_sub(32 << 10)?;
        let Some(location) = lookup(&dir, &name, id, hex) else {
            continue;
        };
        let pack = format!("pack-{hex}.pack");
        return decode(&dir, OsStr::new(&pack), location, id, kind, budget);
    }
    None
}

fn at<const N: usize>(file: &mut File, offset: u64) -> Option<[u8; N]> {
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut buf = [0; N];
    file.read_exact(&mut buf).ok()?;
    Some(buf)
}

struct Location {
    count: u32,
    offset: u64,
    checksum: ObjectId,
}

fn lookup(dir: &Dir, name: &OsStr, id: &ObjectId, hex: &str) -> Option<Location> {
    let (mut index, metadata) = open_file(dir, name).ok()?;
    let size = metadata.len();
    const START: u64 = 8 + 256 * 4;
    if at::<8>(&mut index, 0)? != *b"\xfftOc\0\0\0\x02" {
        return None;
    }
    let fanout = at::<1024>(&mut index, 8)?;
    let entries = |i: usize| u32::from_be_bytes(fanout.as_chunks::<4>().0[i]);
    let count = entries(255);
    // 每项分别占用 20 字节对象 ID、4 字节 CRC 和 4 字节偏移，尾部是两个校验值。
    let large_table = START + 28 * u64::from(count);
    let extra = size.checked_sub(large_table + 40)?;
    if !extra.is_multiple_of(8) || extra / 8 > u64::from(count) {
        return None;
    }
    let checksum = at::<20>(&mut index, size - 40)?;
    if format!("{:x}", sha1::digest::Output::<Sha1>::from(checksum)) != hex {
        return None;
    }
    let prefix = id[0] as usize;
    let mut lo = if prefix == 0 { 0 } else { entries(prefix - 1) };
    let mut hi = entries(prefix);
    if hi > count {
        return None;
    }
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let value = at::<20>(&mut index, START + 20 * u64::from(mid))?;
        match value.cmp(id) {
            std::cmp::Ordering::Less => lo = mid + 1,
            std::cmp::Ordering::Greater => hi = mid,
            std::cmp::Ordering::Equal => {
                let pos = START + 24 * u64::from(count) + 4 * u64::from(mid);
                let raw = u32::from_be_bytes(at(&mut index, pos)?);
                let offset = if raw & 0x8000_0000 == 0 {
                    u64::from(raw)
                } else {
                    let slot = 8 * u64::from(raw & 0x7fff_ffff);
                    if slot >= extra {
                        return None;
                    }
                    u64::from_be_bytes(at(&mut index, large_table + slot)?)
                };
                return Some(Location {
                    count,
                    offset,
                    checksum,
                });
            }
        }
    }
    None
}

fn decode(
    dir: &Dir,
    name: &OsStr,
    location: Location,
    id: &ObjectId,
    kind: &str,
    budget: &mut usize,
) -> Option<Vec<u8>> {
    let (mut pack, metadata) = open_file(dir, name).ok()?;
    let end = metadata.len().checked_sub(20)?;
    if location.offset < 12
        || location.offset >= end
        || at::<8>(&mut pack, 0)? != *b"PACK\0\0\0\x02"
        || u32::from_be_bytes(at(&mut pack, 8)?) != location.count
        || at::<20>(&mut pack, end)? != location.checksum
    {
        return None;
    }
    pack.seek(SeekFrom::Start(location.offset)).ok()?;
    let mut input = pack.take((end - location.offset).min(*budget as u64));
    let mut byte = [0];
    input.read_exact(&mut byte).ok()?;
    let typ = (byte[0] >> 4) & 7;
    if !matches!((typ, kind), (1, "commit") | (2, "tree")) {
        return None;
    }
    let mut size = usize::from(byte[0] & 15);
    let mut shift = 4;
    while byte[0] & 128 != 0 {
        if shift > 18 {
            return None;
        }
        input.read_exact(&mut byte).ok()?;
        size |= usize::from(byte[0] & 127) << shift;
        shift += 7;
    }
    if size > *budget {
        return None;
    }
    let mut data = Vec::new();
    let mut zlib = ZlibDecoder::new(input);
    zlib.by_ref()
        .take(size as u64 + 1)
        .read_to_end(&mut data)
        .ok()?;
    *budget = budget.checked_sub(size.max(zlib.total_in() as usize))?;
    let digest = Sha1::new()
        .chain_update(format!("{kind} {size}\0"))
        .chain_update(&data)
        .finalize();
    (data.len() == size && digest[..] == *id).then_some(data)
}
