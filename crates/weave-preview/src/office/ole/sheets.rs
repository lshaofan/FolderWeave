use super::*;
fn record<'a>(v: &'a [u8], p: &mut usize) -> Option<(u16, &'a [u8])> {
    let kind = word(v, *p)?;
    let len = word(v, *p + 2)? as usize;
    *p += 4;
    let body = v.get(*p..*p + len)?;
    *p += len;
    Some((kind, body))
}
fn string(v: &[u8], p: &mut usize, short: bool) -> Option<String> {
    let n = if short {
        *v.get(*p)? as usize
    } else {
        word(v, *p)? as usize
    };
    *p += if short { 1 } else { 2 };
    let flags = *v.get(*p)?;
    *p += 1;
    let mut skip = 0;
    if flags & 8 != 0 {
        skip += 4 * word(v, *p)? as usize;
        *p += 2;
    }
    if flags & 4 != 0 {
        skip += uint(v, *p)?;
        *p += 4;
    }
    let size = n * (1 + usize::from(flags & 1));
    let data = v.get(*p..*p + size)?;
    *p += size + skip;
    if *p > v.len() {
        return None;
    }
    Some(if flags & 1 == 0 {
        data.iter().copied().map(char::from).collect()
    } else {
        wide(data)
    })
}
// BIFF8 的 CONTINUE 仅在字符区中途换记录时携带新的编码位；
// 字符串头、富文本格式和注音数据跨边界则按原字节接续。
struct Shared<'a, 'b> {
    bytes: &'a [u8],
    offset: &'b mut usize,
    part: &'a [u8],
}
impl Shared<'_, '_> {
    fn more(&mut self) -> Option<()> {
        let (kind, part) = record(self.bytes, self.offset)?;
        if kind != 0x3c || part.is_empty() {
            return None;
        }
        self.part = part;
        Some(())
    }
    fn byte(&mut self) -> Option<u8> {
        if self.part.is_empty() {
            self.more()?;
        }
        let (ch, rest) = self.part.split_first()?;
        self.part = rest;
        Some(*ch)
    }
    fn short(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes([self.byte()?, self.byte()?]))
    }
    fn next(&mut self) -> Option<String> {
        let count = usize::from(self.short()?);
        let flags = self.byte()?;
        let mut skip = if flags & 8 != 0 {
            usize::from(self.short()?) * 4
        } else {
            0
        };
        if flags & 4 != 0 {
            skip += usize::from(self.short()?) + (usize::from(self.short()?) << 16);
        }
        let mut units = Vec::with_capacity(count);
        let mut wide = flags & 1 != 0;
        while units.len() < count {
            if self.part.is_empty() {
                self.more()?;
                wide = self.byte()? & 1 != 0;
            }
            if wide && self.part.len() < 2 {
                return None;
            }
            units.push(if wide {
                self.short()?
            } else {
                u16::from(self.byte()?)
            });
        }
        while skip > 0 {
            if self.part.is_empty() {
                self.more()?;
            }
            let n = self.part.len().min(skip);
            self.part = &self.part[n..];
            skip -= n;
        }
        Some(String::from_utf16_lossy(&units))
    }
}
fn number(n: f64) -> Option<String> {
    n.is_finite().then(|| n.to_string())
}
fn rk(value: usize) -> Option<String> {
    let v = if value & 2 != 0 {
        ((value as i32) >> 2) as f64
    } else {
        f64::from_bits(((value & !3) as u64) << 32)
    };
    number(if value & 1 != 0 { v / 100. } else { v })
}
fn put(s: &mut Sheet, r: usize, c: usize, text: String, budget: &mut usize) -> Option<()> {
    s.total_rows = s.total_rows.max(r + 1);
    if r >= 1000 || c >= 128 {
        s.truncated = true;
        return Some(());
    }
    *budget = budget.checked_sub(text.len() + 24)?;
    s.rows.resize_with(s.rows.len().max(r + 1), Vec::new);
    let row = &mut s.rows[r];
    row.resize(row.len().max(c + 1), String::new());
    row[c] = text;
    Some(())
}
pub(super) fn xls(bytes: &[u8]) -> Option<Document> {
    let mut offset = 0;
    let mut index = vec![];
    let mut truncated = false;
    let mut strings = vec![];
    let (kind, bof) = record(bytes, &mut offset)?;
    if kind != 0x809 || word(bof, 0)? != 0x600 || word(bof, 2)? != 5 {
        return None;
    }
    loop {
        let (kind, data) = record(bytes, &mut offset)?;
        match kind {
            0x2f => return None,
            0x85 if data.get(4..6)? == [0, 0] => {
                let name = string(data, &mut 6, true)?;
                if index.len() >= 32 {
                    truncated = true;
                    continue;
                }
                if index.iter().any(|(n, _)| n == &name) {
                    return None;
                }
                index.push((name, uint(data, 0)?));
            }
            0xfc => {
                let n = uint(data, 4)?;
                if n > 100_000 {
                    return None;
                }
                let mut sst = Shared {
                    bytes,
                    offset: &mut offset,
                    part: data.get(8..)?,
                };
                for _ in 0..n {
                    strings.push(sst.next()?);
                }
            }
            0xa => break,
            _ => {}
        }
    }
    let mut sheets = vec![];
    let mut budget = 4 * 1024 * 1024usize;
    for (name, mut p) in index {
        let mut s = Sheet {
            name,
            ..Default::default()
        };
        let (kind, bof) = record(bytes, &mut p)?;
        if kind != 0x809 || word(bof, 2)? != 0x10 {
            return None;
        }
        let mut frozen = false;
        let mut depth = 0;
        loop {
            let (kind, b) = record(bytes, &mut p)?;
            match kind {
                0x809 => depth += 1,
                0xa if depth > 0 => depth -= 1,
                0xa => break,
                _ if depth != 0 => {}
                0x23e => frozen = word(b, 0)? & 8 != 0,
                0x41 => {
                    s.frozen_columns = word(b, 0)? as usize;
                    s.frozen_rows = word(b, 2)? as usize;
                }
                0xfd | 0x203 | 0x27e | 0x204 | 0x205 | 0x6 | 0xbd => {
                    let r = word(b, 0)? as usize;
                    let c = word(b, 2)? as usize;
                    let value = match kind {
                        0xfd => strings.get(uint(b, 6)?)?.clone(),
                        0x203 | 0x6 => {
                            if kind == 6 && word(b, 12)? == 0xffff {
                                continue;
                            }
                            number(f64::from_le_bytes(b.get(6..14)?.try_into().ok()?))?
                        }
                        0x27e => rk(uint(b, 6)?)?,
                        0x204 => string(b, &mut 6, false)?,
                        0x205 if *b.get(7)? == 0 => if b[6] == 0 { "FALSE" } else { "TRUE" }.into(),
                        0xbd => {
                            for (i, record) in b
                                .get(4..b.len().checked_sub(2)?)?
                                .as_chunks::<6>()
                                .0
                                .iter()
                                .enumerate()
                            {
                                put(&mut s, r, c + i, rk(uint(record, 2)?)?, &mut budget)?;
                            }
                            continue;
                        }
                        _ => continue,
                    };
                    put(&mut s, r, c, value, &mut budget)?;
                }
                _ => {}
            }
        }
        if !frozen {
            s.frozen_rows = 0;
            s.frozen_columns = 0;
        }
        sheets.push(s);
    }
    (!sheets.is_empty()).then_some(Document {
        truncated,
        sheets,
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_strings_can_continue_in_a_different_encoding() {
        let mut v = vec![];
        let mut add = |id: u16, payload: &[u8]| {
            v.extend(id.to_le_bytes());
            v.extend((payload.len() as u16).to_le_bytes());
            v.extend(payload);
        };
        add(0x809, &[0, 6, 5, 0]);
        add(0x85, &[48, 0, 0, 0, 0, 0, 1, 0, b'S']);
        add(0xfc, &[1, 0, 0, 0, 1, 0, 0, 0, 2, 0, 0, b'A']);
        add(0x3c, &[1, 0x2d, 0x4e]);
        add(0x0a, &[]);
        add(0x809, &[0, 6, 0x10, 0]);
        add(0xfd, &[0; 10]);
        add(0x0a, &[]);

        let d = xls(&v).unwrap();
        assert_eq!(d.sheets[0].rows[0][0], "A中");
    }
}

#[test]
fn binary_sheet_marks_outside_column_without_expanding_sparse_rows() {
    let mut s = Sheet::default();
    let mut budget = 1000;
    put(&mut s, 0, 127, "保留".into(), &mut budget).unwrap();
    assert!(!s.truncated);
    put(&mut s, 0, 128, "未投影".into(), &mut budget).unwrap();
    assert!(s.truncated);
    assert_eq!(s.rows[0].len(), 128);
}
