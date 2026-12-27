//! 只读 PSD 文件末尾的合成通道。跳过缩略图与各图层，不能拿它们替代缺少的合成图。
use super::{io, Preview};
use base64::{engine::general_purpose::STANDARD, Engine};
use io::{ErrorKind, Read};
fn take<'a>(data: &mut &'a [u8], n: usize) -> io::Result<&'a [u8]> {
    data.split_off(..n).ok_or(ErrorKind::InvalidData.into())
}
fn short(data: &mut &[u8]) -> io::Result<usize> {
    let mut buf = [0; 2];
    data.read_exact(&mut buf)?;
    Ok(u16::from_be_bytes(buf) as usize)
}
fn long(data: &mut &[u8]) -> io::Result<usize> {
    let mut buf = [0; 4];
    data.read_exact(&mut buf)?;
    Ok(u32::from_be_bytes(buf) as usize)
}
fn unpack(mut src: &[u8], out: &mut [u8]) -> io::Result<()> {
    let mut pos = 0;
    while !src.is_empty() {
        let cmd = take(&mut src, 1)?[0];
        if cmd == 128 {
            continue;
        }
        let count = if cmd < 128 {
            usize::from(cmd) + 1
        } else {
            257 - usize::from(cmd)
        };
        let dst = out
            .get_mut(pos..pos + count)
            .ok_or(ErrorKind::InvalidData)?;
        if cmd < 128 {
            dst.copy_from_slice(take(&mut src, count)?);
        } else {
            dst.fill(take(&mut src, 1)?[0]);
        }
        pos += count;
    }
    if pos != out.len() {
        return Err(ErrorKind::InvalidData.into());
    }
    Ok(())
}

// Photoshop 可能保留“请开启兼容模式”的占位像素；Version Info 的
// hasRealMergedData 为 false 时，不得将它当作实际图像。
fn check_resources(mut resources: &[u8]) -> io::Result<()> {
    while !resources.is_empty() {
        if take(&mut resources, 4)? != b"8BIM" {
            return Err(ErrorKind::InvalidData.into());
        }
        let id = short(&mut resources)?;
        let name_len = usize::from(take(&mut resources, 1)?[0]);
        take(
            &mut resources,
            name_len + usize::from(name_len.is_multiple_of(2)),
        )?;
        let n = long(&mut resources)?;
        let data = take(&mut resources, n)?;
        take(&mut resources, n % 2)?;
        if id == 0x0421 && data.get(4) != Some(&1) {
            return Err(ErrorKind::InvalidInput.into());
        }
    }
    Ok(())
}

pub(super) fn decode(mut data: &[u8]) -> io::Result<Preview> {
    if take(&mut data, 4)? != b"8BPS" || short(&mut data)? != 1 || take(&mut data, 6)? != [0; 6] {
        return Err(ErrorKind::InvalidData.into());
    }
    let channels = short(&mut data)?;
    let h = long(&mut data)?;
    let w = long(&mut data)?;
    let depth = short(&mut data)?;
    let color = short(&mut data)?;
    if !matches!(channels, 3 | 4) || depth != 8 || color != 3 {
        return Err(ErrorKind::InvalidInput.into());
    }
    if !(1..=16384).contains(&h) || !(1..=16384).contains(&w) || w * h > 8_000_000 {
        return Err(ErrorKind::OutOfMemory.into());
    }
    let color_data_len = long(&mut data)?;
    take(&mut data, color_data_len)?;
    let resource_len = long(&mut data)?;
    check_resources(take(&mut data, resource_len)?)?;
    let layers_len = long(&mut data)?;
    // 仅负图层计数声明首个额外通道是合成透明度。其余额外通道是独立选区，
    // 仍完整消费并校验行数据，但绝不应用到最终像素的 alpha。
    let mut layers = take(&mut data, layers_len)?;
    let has_alpha = if layers.is_empty() {
        false
    } else {
        let info_len = long(&mut layers)?;
        let mut info = take(&mut layers, info_len)?;
        !info.is_empty() && (short(&mut info)? as i16) < 0
    };
    if has_alpha && channels != 4 {
        return Err(ErrorKind::InvalidData.into());
    }
    let kind = short(&mut data)?;
    if kind > 1 {
        return Err(ErrorKind::InvalidInput.into());
    }
    let mut lengths = if kind == 1 {
        take(&mut data, 2 * channels * h)?
    } else {
        &[]
    };
    let mut pixels = vec![255; w * h * 4];
    let mut row = vec![0u8; w];
    for channel in 0..channels {
        for dst in pixels.chunks_exact_mut(w * 4) {
            let values = if kind == 1 {
                unpack(take(&mut data, short(&mut lengths)?)?, &mut row)?;
                &row[..]
            } else {
                take(&mut data, w)?
            };
            if channel == 3 && !has_alpha {
                continue;
            }
            for (pixel, &value) in dst.as_chunks_mut::<4>().0.iter_mut().zip(values) {
                pixel[channel] = value;
            }
        }
    }
    if !data.is_empty() {
        return Err(ErrorKind::InvalidData.into());
    }
    let mut png = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png, w as u32, h as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header()?.write_image_data(&pixels)?;
    }
    if png.len() > 14 * 1024 * 1024 {
        return Err(ErrorKind::OutOfMemory.into());
    }
    Ok(Preview::Composite {
        width: w as u32,
        height: h as u32,
        data_url: format!("data:image/png;base64,{}", STANDARD.encode(png)),
    })
}
