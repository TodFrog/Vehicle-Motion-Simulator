//! Turns a chosen PNG into a small picture that carries pixels only.
use std::io::Cursor;

/// Largest file that is opened, bytes.
pub const FILE_LIMIT: u64 = 20 * 1024 * 1024;
const SIDE_LIMIT: u32 = 8192;
const PIXEL_LIMIT: u64 = 16_000_000;
const SMALLEST: u32 = 32;
/// Largest stored picture. It is always twice as wide as high.
pub const WIDTH: u32 = 512;
/// Memory the decoder may use besides the pixels, bytes.
const DECODER_LIMIT: usize = 32 * 1024 * 1024;

pub struct Pixels {
    pub width: u32,
    pub height: u32,
    /// Not premultiplied.
    pub rgba: Vec<u8>,
}

fn decode(bytes: &[u8], side: u32, pixels: u64) -> Result<Pixels, String> {
    let damaged = |e: png::DecodingError| format!("PNG를 읽을 수 없습니다: {e}");
    let limits = png::Limits {
        bytes: DECODER_LIMIT,
    };
    let mut decoder = png::Decoder::new_with_limits(Cursor::new(bytes), limits);
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    // Checked before anything but the header is read.
    let header = decoder.read_header_info().map_err(damaged)?;
    let (width, height) = (header.width, header.height);
    if width > side || height > side || u64::from(width) * u64::from(height) > pixels {
        return Err(format!(
            "사진이 너무 큽니다({width}×{height}). 한 변 {side}픽셀, 전체 {}만 픽셀 이하로 줄여 주세요.",
            pixels / 10_000
        ));
    }
    let mut reader = decoder.read_info().map_err(damaged)?;
    let mut data = vec![0; reader.output_buffer_size()];
    let frame = reader.next_frame(&mut data).map_err(damaged)?;
    data.truncate(frame.buffer_size());
    let rgba = match frame.color_type {
        png::ColorType::Rgba => data,
        png::ColorType::Rgb => data
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|c| [c[0], c[1], c[2], 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => data
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|c| [c[0], c[0], c[0], c[1]])
            .collect(),
        png::ColorType::Grayscale => data.iter().flat_map(|&c| [c, c, c, 255]).collect(),
        png::ColorType::Indexed => return Err("지원하지 않는 PNG 색 형식입니다.".into()),
    };
    if frame.width != width
        || frame.height != height
        || rgba.len() as u64 != 4 * u64::from(width) * u64::from(height)
    {
        return Err("PNG의 크기 정보와 내용이 맞지 않습니다.".into());
    }
    Ok(Pixels {
        width,
        height,
        rgba,
    })
}

/// Mean colour over the source area of every target pixel, weighted by opacity.
fn shrink(from: &Pixels, width: u32, height: u32) -> Vec<u8> {
    let span = |k: u32, target: u32, source: u32| {
        let at = |k: u32| (u64::from(k) * u64::from(source) / u64::from(target)) as u32;
        let start = at(k);
        start..at(k + 1).max(start + 1)
    };
    let mut out = Vec::with_capacity(4 * width as usize * height as usize);
    for y in 0..height {
        for x in 0..width {
            let mut sum = [0_u64; 4];
            let mut count = 0;
            for v in span(y, height, from.height) {
                for u in span(x, width, from.width) {
                    let k = 4 * (v as usize * from.width as usize + u as usize);
                    let c = &from.rgba[k..k + 4];
                    let alpha = u64::from(c[3]);
                    (0..3).for_each(|i| sum[i] += u64::from(c[i]) * alpha);
                    sum[3] += alpha;
                    count += 1;
                }
            }
            let opaque = sum[3].max(1);
            out.extend([sum[0], sum[1], sum[2]].map(|c| ((c + opaque / 2) / opaque) as u8));
            out.push(((sum[3] + count / 2) / count) as u8);
        }
    }
    out
}

/// Decodes a chosen file and returns a new PNG: at most `WIDTH` wide, twice as wide as high, the
/// original proportions kept by a transparent border, and no text, EXIF, profile or other data.
pub fn import(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let source = decode(bytes, SIDE_LIMIT, PIXEL_LIMIT)?;
    if source.width < SMALLEST || source.height < SMALLEST {
        return Err(format!(
            "사진이 너무 작습니다. 가로와 세로 모두 {SMALLEST}픽셀 이상이어야 합니다."
        ));
    }
    // Small pictures are not enlarged.
    let height = source.height.max(source.width.div_ceil(2)).min(WIDTH / 2);
    let width = 2 * height;
    let scale = (f64::from(width) / f64::from(source.width))
        .min(f64::from(height) / f64::from(source.height))
        .min(1.0);
    let fit = |v: u32, most: u32| ((f64::from(v) * scale).round() as u32).clamp(1, most);
    let (w, h) = (fit(source.width, width), fit(source.height, height));
    let small = shrink(&source, w, h);
    let mut rgba = vec![0; 4 * width as usize * height as usize];
    let (left, top) = (((width - w) / 2) as usize, ((height - h) / 2) as usize);
    for (y, line) in small.chunks_exact(4 * w as usize).enumerate() {
        let at = 4 * ((top + y) * width as usize + left);
        rgba[at..at + line.len()].copy_from_slice(line);
    }
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .and_then(|mut w| w.write_image_data(&rgba))
        .map_err(|e| format!("미리보기를 만들지 못했습니다: {e}"))?;
    Ok(out)
}

/// Bytes that `may_be_stored` needs: signature, then length, name, width and height of the header.
pub const HEAD: usize = 24;

/// Quick look at the start of a stored picture, without decoding it.
pub fn may_be_stored(head: &[u8]) -> bool {
    let number = |k: usize| {
        let bytes = head.get(k..k + 4)?;
        Some(u32::from_be_bytes(bytes.try_into().ok()?))
    };
    head.starts_with(b"\x89PNG\r\n\x1a\n")
        && head.get(12..16) == Some(b"IHDR")
        && matches!((number(16), number(20)), (Some(w), Some(h)) if (2..=WIDTH).contains(&w) && u64::from(w) == 2 * u64::from(h))
}

/// Decodes a stored picture. Anything `import` could not have made is refused.
pub fn stored(bytes: &[u8]) -> Result<Pixels, String> {
    let limit = u64::from(WIDTH) * u64::from(WIDTH / 2);
    let pixels = decode(bytes, WIDTH, limit)?;
    if pixels.width != 2 * pixels.height {
        return Err("저장된 사진의 비율이 맞지 않습니다.".into());
    }
    Ok(pixels)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Synthetic picture: a colour gradient, with text that must not survive.
    pub fn sample(width: u32, height: u32, color: png::ColorType) -> Vec<u8> {
        let channels = color.samples();
        let data: Vec<u8> = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .flat_map(|(x, y)| {
                let c = [(x * 255 / width) as u8, (y * 255 / height) as u8, 90, 255];
                match channels {
                    1 => vec![c[0]],
                    2 => vec![c[0], 255],
                    n => c[..n].to_vec(),
                }
            })
            .collect();
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(color);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .add_text_chunk("Author".into(), "SECRET-OWNER".into())
            .unwrap();
        let mut writer = encoder.write_header().unwrap();
        writer
            .write_chunk(png::chunk::eXIf, b"SECRET-PLACE")
            .unwrap();
        writer.write_image_data(&data).unwrap();
        drop(writer);
        out
    }

    fn chunks(png: &[u8]) -> Vec<[u8; 4]> {
        let mut at = 8;
        let mut out = Vec::new();
        while at < png.len() {
            let length = u32::from_be_bytes(png[at..at + 4].try_into().unwrap()) as usize;
            out.push(png[at + 4..at + 8].try_into().unwrap());
            at += 12 + length;
        }
        out
    }

    #[test]
    fn only_pixels_survive_in_the_original_proportions() {
        for (w, h, color) in [
            (1200, 500, png::ColorType::Rgb),
            (300, 900, png::ColorType::Rgba),
            (64, 40, png::ColorType::Grayscale),
            (2001, 1001, png::ColorType::GrayscaleAlpha),
            (33, 777, png::ColorType::Rgb),
        ] {
            let source = sample(w, h, color);
            assert!(chunks(&source).contains(b"eXIf"));
            let small = import(&source).unwrap();
            assert!(
                chunks(&small)
                    .iter()
                    .all(|c| [b"IHDR", b"IDAT", b"IEND"].contains(&c))
            );
            assert!(may_be_stored(&small[..HEAD]) && !may_be_stored(&source[..HEAD]));
            let p = stored(&small).unwrap();
            assert!(p.width == 2 * p.height && p.width <= WIDTH, "{w} {h}");
            let opaque = |x: u32, y: u32| p.rgba[4 * (y * p.width + x) as usize + 3] > 0;
            let across = (0..p.width).filter(|&x| opaque(x, p.height / 2)).count() as f64;
            let down = (0..p.height).filter(|&y| opaque(p.width / 2, y)).count() as f64;
            let error = across - down * f64::from(w) / f64::from(h);
            assert!(
                error.abs() <= 1.0 + f64::from(w) / f64::from(h),
                "{w} {h}: {error}"
            );
        }
    }

    #[test]
    fn unsafe_or_damaged_pictures_are_refused() {
        let good = sample(80, 60, png::ColorType::Rgb);
        assert!(import(&good[..good.len() / 2]).is_err());
        assert!(import(b"not a picture").is_err());
        assert!(import(&[]).is_err());
        assert!(import(&sample(31, 60, png::ColorType::Rgb)).is_err());
        // Only the header claims a huge size, and no memory is taken for it.
        for (w, h) in [(60_000, 60_000), (8193, 40), (8000, 8000)] {
            let mut out = Vec::new();
            let encoder = png::Encoder::new(&mut out, w, h);
            drop(encoder.write_header().unwrap());
            let error = import(&out).unwrap_err();
            assert!(error.contains("너무 큽니다"), "{error}");
        }
        // A stored picture is never larger than the ones made here.
        assert!(stored(&sample(1024, 512, png::ColorType::Rgba)).is_err());
        assert!(stored(&sample(300, 200, png::ColorType::Rgba)).is_err());
    }
}
