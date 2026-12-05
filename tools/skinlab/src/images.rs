//! Turning resource bytes into images: PNG/GIF/JPEG as they are, and the Windows DIB
//! formats (BITMAP and ICON resources have no file header) into RGBA with their alpha kept.

use image::{ImageFormat, RgbaImage};

/// What kind of data a resource holds, from its first bytes.
pub fn sniff(b: &[u8]) -> &'static str {
    if b.starts_with(b"\x89PNG") {
        "png"
    } else if b.starts_with(b"GIF8") {
        "gif"
    } else if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "jpeg"
    } else if b.starts_with(b"BM") {
        "bmp"
    } else if b.len() >= 40 && u32::from_le_bytes([b[0], b[1], b[2], b[3]]) == 40 {
        "dib" // BITMAPINFOHEADER without a file header
    } else if b.starts_with(&[0xFF, 0xFE]) || b.starts_with(&[0xEF, 0xBB, 0xBF]) || b.first() == Some(&b'<') {
        if is_markup(b) { "xml" } else { "text" }
    } else if b.len() > 1 && b[1] == 0 && b[0] == b'<' {
        "xml" // UTF-16 without a BOM
    } else {
        "binary"
    }
}

fn is_markup(b: &[u8]) -> bool {
    let s = text_of(b);
    let t = s.trim_start();
    t.starts_with('<')
}

/// Decodes text that may be UTF-16 (with or without BOM) or UTF-8.
pub fn text_of(b: &[u8]) -> String {
    if b.starts_with(&[0xFF, 0xFE]) || (b.len() > 1 && b[1] == 0) {
        let start = if b.starts_with(&[0xFF, 0xFE]) { 2 } else { 0 };
        let w: Vec<u16> = b[start..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&w)
    } else {
        let start = if b.starts_with(&[0xEF, 0xBB, 0xBF]) { 3 } else { 0 };
        String::from_utf8_lossy(&b[start..]).into_owned()
    }
}

/// Decodes any image resource to RGBA.
pub fn decode(b: &[u8], format: &str, icon: bool) -> Option<RgbaImage> {
    match format {
        "png" => image::load_from_memory_with_format(b, ImageFormat::Png).ok().map(|i| i.to_rgba8()),
        "gif" => image::load_from_memory_with_format(b, ImageFormat::Gif).ok().map(|i| i.to_rgba8()),
        "jpeg" => image::load_from_memory_with_format(b, ImageFormat::Jpeg).ok().map(|i| i.to_rgba8()),
        "bmp" => decode_dib(&b[14.min(b.len())..], false).or_else(|| image::load_from_memory_with_format(b, ImageFormat::Bmp).ok().map(|i| i.to_rgba8())),
        "dib" => decode_dib(b, icon),
        _ => None,
    }
}

fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
fn i32le(b: &[u8], o: usize) -> i32 {
    u32le(b, o) as i32
}
fn u16le(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}

/// A DIB (BITMAPINFOHEADER + optional palette/masks + pixels). For icons the height is
/// doubled and an AND mask follows. 32-bit pixels keep their alpha (un-premultiplied when
/// the data is premultiplied, as the player's own bitmaps usually are).
pub fn decode_dib(b: &[u8], icon: bool) -> Option<RgbaImage> {
    if b.len() < 40 {
        return None;
    }
    let hsize = u32le(b, 0) as usize;
    let w = i32le(b, 4);
    let mut h = i32le(b, 8);
    let bpp = u16le(b, 14);
    let comp = u32le(b, 16);
    let clr_used = u32le(b, 32) as usize;
    if w <= 0 || h == 0 || w > 16384 || h.abs() > 32768 {
        return None;
    }
    if icon {
        h /= 2;
    }
    let top_down = h < 0;
    let (w, h) = (w as usize, h.unsigned_abs() as usize);
    let mut off = hsize;
    let mut masks = (0x00FF_0000u32, 0x0000_FF00u32, 0x0000_00FFu32, 0xFF00_0000u32);
    if comp == 3 || comp == 6 {
        // BI_BITFIELDS: masks follow a 40-byte header, or are inside a v4/v5 header
        let mo = if hsize >= 52 { 40 } else { off };
        if b.len() < mo + 12 {
            return None;
        }
        masks.0 = u32le(b, mo);
        masks.1 = u32le(b, mo + 4);
        masks.2 = u32le(b, mo + 8);
        if hsize >= 56 || comp == 6 {
            masks.3 = if b.len() >= mo + 16 { u32le(b, mo + 12) } else { 0 };
        } else if bpp == 32 {
            masks.3 = 0;
        }
        if hsize == 40 {
            off += if comp == 6 { 16 } else { 12 };
        }
    } else if comp != 0 {
        return None; // RLE: rare in UI art; skip
    }
    let palette_len = if bpp <= 8 { if clr_used > 0 { clr_used } else { 1 << bpp } } else { 0 };
    let palette: Vec<[u8; 4]> = (0..palette_len)
        .filter_map(|i| b.get(off + i * 4..off + i * 4 + 4).map(|p| [p[2], p[1], p[0], 255]))
        .collect();
    off += palette_len * 4;
    let stride = (w * bpp as usize).div_ceil(32) * 4;
    if b.len() < off + stride * h {
        return None;
    }
    let mut img = RgbaImage::new(w as u32, h as u32);
    let shift = |m: u32| if m == 0 { 0 } else { m.trailing_zeros() };
    let scale = |v: u32, m: u32| -> u8 {
        if m == 0 {
            return 255;
        }
        let bits = (m >> shift(m)).count_ones();
        let max = (1u32 << bits) - 1;
        ((v * 255 + max / 2) / max.max(1)) as u8
    };
    let mut any_alpha = false;
    for y in 0..h {
        let row = &b[off + stride * y..off + stride * (y + 1)];
        let yy = if top_down { y } else { h - 1 - y };
        for x in 0..w {
            let px = match bpp {
                32 | 16 => {
                    let v = if bpp == 32 { u32le(row, x * 4) } else { u16le(row, x * 2) as u32 };
                    let (mr, mg, mb, ma) = if bpp == 16 && comp == 0 { (0x7C00, 0x03E0, 0x001F, 0) } else { masks };
                    let a = if ma != 0 { scale((v & ma) >> shift(ma), ma) } else { 255 };
                    if ma != 0 && a != 0 {
                        any_alpha = true;
                    }
                    [scale((v & mr) >> shift(mr), mr), scale((v & mg) >> shift(mg), mg), scale((v & mb) >> shift(mb), mb), a]
                }
                24 => [row[x * 3 + 2], row[x * 3 + 1], row[x * 3], 255],
                8 => *palette.get(row[x] as usize).unwrap_or(&[0, 0, 0, 255]),
                4 => *palette.get(((row[x / 2] >> if x % 2 == 0 { 4 } else { 0 }) & 0xF) as usize).unwrap_or(&[0, 0, 0, 255]),
                1 => *palette.get(((row[x / 8] >> (7 - x % 8)) & 1) as usize).unwrap_or(&[0, 0, 0, 255]),
                _ => return None,
            };
            img.put_pixel(x as u32, yy as u32, image::Rgba(px));
        }
    }
    // 32-bit with every alpha 0: the alpha byte is unused, the image is opaque
    if bpp == 32 && masks.3 != 0 && !any_alpha {
        for p in img.pixels_mut() {
            p.0[3] = 255;
        }
    }
    // Icons below 32-bit: transparency comes from the AND mask after the pixels
    if icon && bpp < 32 {
        let mstride = w.div_ceil(32) * 4;
        let moff = off + stride * h;
        if b.len() >= moff + mstride * h {
            for y in 0..h {
                let yy = if top_down { y } else { h - 1 - y };
                for x in 0..w {
                    if (b[moff + mstride * y + x / 8] >> (7 - x % 8)) & 1 == 1 {
                        img.get_pixel_mut(x as u32, yy as u32).0[3] = 0;
                    }
                }
            }
        }
    }
    if bpp == 32 && any_alpha {
        unpremultiply(&mut img);
    }
    Some(img)
}

/// The player keeps premultiplied BGRA; when every colour channel is ≤ alpha the image is
/// premultiplied and is turned back into straight alpha for PNG.
fn unpremultiply(img: &mut RgbaImage) {
    let premul = img.pixels().all(|p| p.0[0] <= p.0[3] && p.0[1] <= p.0[3] && p.0[2] <= p.0[3]);
    if !premul {
        return;
    }
    for p in img.pixels_mut() {
        let a = p.0[3] as u32;
        if a > 0 && a < 255 {
            for c in 0..3 {
                p.0[c] = ((p.0[c] as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dib32(w: i32, h: i32, px: &[[u8; 4]]) -> Vec<u8> {
        let mut b = vec![0u8; 40];
        b[0..4].copy_from_slice(&40u32.to_le_bytes());
        b[4..8].copy_from_slice(&w.to_le_bytes());
        b[8..12].copy_from_slice(&h.to_le_bytes());
        b[12..14].copy_from_slice(&1u16.to_le_bytes());
        b[14..16].copy_from_slice(&32u16.to_le_bytes());
        for p in px {
            b.extend_from_slice(&[p[2], p[1], p[0], p[3]]); // BGRA
        }
        b
    }

    #[test]
    fn dib_bottom_up_with_premultiplied_alpha() {
        // 2x1, bottom-up: half-transparent red (premultiplied 128,0,0,128) and opaque blue
        let b = dib32(2, 1, &[[128, 0, 0, 128], [0, 0, 255, 255]]);
        assert_eq!(sniff(&b), "dib");
        let img = decode_dib(&b, false).unwrap();
        assert_eq!(img.get_pixel(0, 0).0, [255, 0, 0, 128]);
        assert_eq!(img.get_pixel(1, 0).0, [0, 0, 255, 255]);
    }

    #[test]
    fn dib_with_unused_alpha_is_opaque() {
        let b = dib32(1, 2, &[[10, 20, 30, 0], [40, 50, 60, 0]]);
        let img = decode_dib(&b, false).unwrap();
        assert_eq!(img.get_pixel(0, 1).0, [10, 20, 30, 255]); // first row stored is the bottom
        assert_eq!(img.get_pixel(0, 0).0, [40, 50, 60, 255]);
    }

    #[test]
    fn text_and_markup() {
        assert_eq!(sniff(b"<duixml>"), "xml");
        let utf16: Vec<u8> = "<uifile/>".encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        assert_eq!(sniff(&utf16), "xml");
        assert_eq!(text_of(&utf16), "<uifile/>");
    }
}
