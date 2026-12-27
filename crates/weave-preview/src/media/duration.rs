//! 从已授权的随机访问句柄核验时间轴。与快速预览不同，未知时长不能作为有效时间码的凭据。
use std::io::{Read, Seek, SeekFrom};

/// 跳过媒体载荷，只读有界数量的容器头，绝不在 mdat 内搜索偶然出现的 moov 字样。
pub fn checked_duration_ms(
    file: &mut (impl Read + Seek),
    active: impl Fn() -> bool,
) -> Option<u64> {
    if !active() {
        return None;
    }
    let end = file.seek(SeekFrom::End(0)).ok()?;
    let mut reader = Reader {
        file,
        active,
        left: 8192,
    };
    let header = reader.at::<12>(0)?;
    if &header[..4] == b"RIFF" && &header[8..] == b"WAVE" {
        if u64::from(u32::from_le_bytes(header[4..8].try_into().ok()?)) + 8 != end {
            return None;
        }
        return reader.wave(end);
    }
    if &header[4..8] != b"ftyp" {
        return None;
    }
    let mut movie = None;
    let mut media = false;
    let mut pos = 0;
    while pos < end {
        let (kind, body, next) = reader.atom(pos, end)?;
        match &kind {
            b"ftyp" if pos != 0 || next - body < 4 => return None,
            b"moov" if movie.is_none() => movie = Some((body, next)),
            b"moov" => return None,
            b"mdat" => media |= next > body,
            _ => {}
        }
        pos = next;
    }
    if !media {
        return None;
    }
    let (mut pos, end) = movie?;
    let mut duration = None;
    while pos < end {
        let (kind, body, next) = reader.atom(pos, end)?;
        if &kind == b"mvhd" {
            if duration.is_some() || next - body < 20 {
                return None;
            }
            let short = reader.at::<20>(body)?;
            let (ticks, scale) = match short[0] {
                0 => {
                    let ticks = u32::from_be_bytes(short[16..20].try_into().ok()?);
                    if ticks == u32::MAX {
                        return None;
                    }
                    (
                        u64::from(ticks),
                        u32::from_be_bytes(short[12..16].try_into().ok()?),
                    )
                }
                1 if next - body >= 32 => {
                    let fields = reader.at::<12>(body + 20)?;
                    let ticks = u64::from_be_bytes(fields[4..12].try_into().ok()?);
                    if ticks == u64::MAX {
                        return None;
                    }
                    (ticks, u32::from_be_bytes(fields[..4].try_into().ok()?))
                }
                _ => return None,
            };
            // 全 1 表示未知。向下取整，不能把真实结束点之外的 1 毫秒当作有效。
            duration = Some(
                u64::try_from((u128::from(ticks) * 1000).checked_div(u128::from(scale))?).ok()?,
            );
        }
        pos = next;
    }
    duration.filter(|d| *d > 0)
}

struct Reader<'a, R, F> {
    file: &'a mut R,
    active: F,
    left: usize,
}
impl<R: Read + Seek, F: Fn() -> bool> Reader<'_, R, F> {
    fn at<const N: usize>(&mut self, pos: u64) -> Option<[u8; N]> {
        self.left = self.left.checked_sub(1)?;
        if !(self.active)() {
            return None;
        }
        self.file.seek(SeekFrom::Start(pos)).ok()?;
        let mut bytes = [0; N];
        self.file.read_exact(&mut bytes).ok()?;
        Some(bytes)
    }
    fn atom(&mut self, pos: u64, end: u64) -> Option<([u8; 4], u64, u64)> {
        if end - pos < 8 {
            return None;
        }
        let h = self.at::<8>(pos)?;
        let (size, header) = match u32::from_be_bytes(h[..4].try_into().ok()?) {
            0 => (end - pos, 8),
            1 if end - pos >= 16 => (u64::from_be_bytes(self.at(pos + 8)?), 16),
            n => (u64::from(n), 8),
        };
        if size < header || size > end - pos {
            return None;
        }
        Some((h[4..].try_into().ok()?, pos + header, pos + size))
    }
    fn wave(&mut self, end: u64) -> Option<u64> {
        let mut pos = 12;
        let mut format = None;
        let mut data = None;
        while pos < end {
            if end - pos < 8 {
                return None;
            }
            let h = self.at::<8>(pos)?;
            let size = u64::from(u32::from_le_bytes(h[4..].try_into().ok()?));
            pos += 8;
            if size > end - pos {
                return None;
            }
            match &h[..4] {
                b"fmt " if size >= 16 && format.is_none() => {
                    let f = self.at::<16>(pos)?;
                    let encoding = u16::from_le_bytes(f[..2].try_into().ok()?);
                    let channels = u16::from_le_bytes(f[2..4].try_into().ok()?);
                    let rate = u32::from_le_bytes(f[4..8].try_into().ok()?);
                    let byte_rate = u32::from_le_bytes(f[8..12].try_into().ok()?);
                    let align = u16::from_le_bytes(f[12..14].try_into().ok()?);
                    let bits = u16::from_le_bytes(f[14..].try_into().ok()?);
                    if !matches!(encoding, 1 | 3)
                        || align == 0
                        || channels.checked_mul(bits.div_ceil(8))? != align
                        || rate.checked_mul(u32::from(align))? != byte_rate
                    {
                        return None;
                    }
                    format = Some((u64::from(byte_rate), u64::from(align)));
                }
                b"data" if data.is_none() => data = Some(size),
                b"fmt " | b"data" => return None,
                _ => {}
            }
            pos += size + (size % 2);
        }
        let (rate, align) = format?;
        let size = data?;
        if pos != end || size % align != 0 {
            return None;
        }
        (size * 1000).checked_div(rate).filter(|d| *d > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    fn atom(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut bytes = (8 + data.len() as u32).to_be_bytes().to_vec();
        bytes.extend(kind);
        bytes.extend(data);
        bytes
    }
    fn movie(ticks: u64, scale: u32) -> Vec<u8> {
        let mut body = vec![0; 112];
        body[0] = 1;
        body[20..24].copy_from_slice(&scale.to_be_bytes());
        body[24..32].copy_from_slice(&ticks.to_be_bytes());
        atom(b"moov", &atom(b"mvhd", &body))
    }
    #[test]
    fn large_box_skips_false_movie_and_rejects_unknown_or_truncated_duration() {
        let header = atom(b"ftyp", b"isom0000");
        let mut bytes = header.clone();
        let decoy = movie(9000, 1000);
        bytes.extend(b"\0\0\0\x01mdat");
        bytes.extend((decoy.len() as u64 + 16).to_be_bytes());
        bytes.extend(decoy);
        let read = |bytes: Vec<u8>| checked_duration_ms(&mut Cursor::new(bytes), || true);
        assert_eq!(read(bytes.clone()), None);
        let file = |scale, ticks| [bytes.clone(), movie(ticks, scale)].concat();
        assert_eq!(read(file(10000, 10009)), Some(1000));
        assert_eq!(read(file(0, 1)), None);
        assert_eq!(read(file(1000, u64::MAX)), None);
        let mut bad = file(1000, 1);
        bad.pop();
        assert_eq!(read(bad), None);
        let mut interrupted = Cursor::new(file(1000, 1000));
        assert_eq!(checked_duration_ms(&mut interrupted, || false), None);
        assert_eq!(interrupted.position(), 0);
    }
}
