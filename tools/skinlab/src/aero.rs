//! The Windows 7 window frame ("Aero"): caption buttons, their glows and glyphs, the
//! frame edges and the glass streak texture, from the volume's aero.msstyles; and the
//! user's own glass colour from their registry.
//!
//! A packed theme keeps class names in a CMAP resource and every property in VARIANT
//! "NORMAL": a 32-byte header (name, type, class, part, state, short value, -, size)
//! and the value, padded to 8 bytes. With Aero on, Windows 7 drew the frame from the
//! DWMWindow class: one atlas picture (a STREAM resource) and, per part, its rectangle
//! in the atlas (property 8002), its number of state pictures stacked downwards (2401)
//! and its stretch margins (3601).

use crate::project::*;
use crate::steps::resources_of;
use anyhow::{Context, Result, bail};
use pelite::FileMap;
use std::collections::BTreeMap;
use std::path::Path;

const TMT_DISKSTREAM: i32 = 213;
const TMT_IMAGECOUNT: i32 = 2401;
const TMT_SIZINGMARGINS: i32 = 3601;
const TMT_CONTENTMARGINS: i32 = 3602;
const TMT_ATLASRECT: i32 = 8002;

/// Readable names for the DWMWindow parts Kororythm uses (Windows 7's numbering).
pub fn part_name(part: i32) -> Option<&'static str> {
    Some(match part {
        3 => "caption-max",
        4 => "caption-max-inactive",
        5 => "caption-min",
        6 => "caption-min-inactive",
        7 => "caption-close",
        8 => "caption-close-inactive",
        9 => "caption-close-alone",
        10 => "caption-close-alone-inactive",
        11 => "glow-close",
        16 => "glow-caption",
        12 => "glyph-close-96",
        13 => "glyph-close-120",
        14 => "glyph-close-144",
        15 => "glyph-close-192",
        17 => "glyph-help-96",
        18 => "glyph-help-120",
        19 => "glyph-help-144",
        20 => "glyph-help-192",
        21 => "glyph-max-96",
        22 => "glyph-max-120",
        23 => "glyph-max-144",
        24 => "glyph-max-192",
        25 => "glyph-min-96",
        26 => "glyph-min-120",
        27 => "glyph-min-144",
        28 => "glyph-min-192",
        29 => "glyph-restore-96",
        30 => "glyph-restore-120",
        31 => "glyph-restore-144",
        32 => "glyph-restore-192",
        34 => "glass-side",
        40 => "glass-reflection",
        _ => return None,
    })
}

#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct Part {
    pub part: i32,
    pub name: String,
    pub rect: [i32; 4],
    pub frames: i32,
    pub sizing: Option<[i32; 4]>,
    pub content: Option<[i32; 4]>,
}

#[derive(Debug, Default)]
pub struct Theme {
    pub classes: Vec<String>,
    pub props: Vec<(i32, i32, i32, i32, i32, i32, Vec<u8>)>, // name, type, class, part, state, short, data
    pub streams: BTreeMap<String, Vec<u8>>,
}

/// Reads a packed theme's class names and properties.
pub fn read_theme(path: &Path) -> Result<Theme> {
    let map = FileMap::open(path).with_context(|| format!("can't open {}", path.display()))?;
    let mut t = Theme::default();
    let mut variant = None;
    for (kind, name, _, bytes) in resources_of(&map)? {
        match kind.as_str() {
            "CMAP" => t.classes = cmap(&bytes),
            "VARIANT" if name == "NORMAL" || variant.is_none() => variant = Some(bytes),
            "STREAM" => {
                t.streams.insert(name.trim_start_matches('#').to_string(), bytes);
            }
            _ => {}
        }
    }
    let v = variant.context("the theme has no property table")?;
    let mut o = 0;
    while o + 32 <= v.len() {
        let i = |k: usize| i32::from_le_bytes(v[o + k * 4..o + k * 4 + 4].try_into().unwrap());
        let (name, typ, class, part, state, short, size) = (i(0), i(1), i(2), i(3), i(4), i(5), i(7));
        o += 32;
        let mut data = vec![];
        if short == 0 {
            let size = size.max(0) as usize;
            if o + size > v.len() {
                break;
            }
            data = v[o..o + size].to_vec();
            o = (o + size).div_ceil(8) * 8;
        }
        t.props.push((name, typ, class, part, state, short, data));
    }
    Ok(t)
}

/// Class names: UTF-16, each ending in a null and padded to 8 bytes.
fn cmap(b: &[u8]) -> Vec<String> {
    let mut out = vec![];
    let mut i = 0;
    while i + 1 < b.len() {
        let mut j = i;
        while j + 1 < b.len() && (b[j] != 0 || b[j + 1] != 0) {
            j += 2;
        }
        let w: Vec<u16> = b[i..j].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        out.push(String::from_utf16_lossy(&w));
        i = (j + 2).div_ceil(8) * 8;
    }
    out
}

impl Theme {
    pub fn class(&self, name: &str) -> Option<i32> {
        self.classes.iter().position(|c| c.eq_ignore_ascii_case(name)).map(|i| i as i32)
    }
    fn ints(&self, class: i32, part: i32, name: i32) -> Option<Vec<i32>> {
        self.props.iter().find(|p| p.2 == class && p.3 == part && p.4 == 0 && p.0 == name).map(|p| {
            if p.6.is_empty() { vec![p.5] } else { p.6.chunks_exact(4).map(|c| i32::from_le_bytes(c.try_into().unwrap())).collect() }
        })
    }
    /// The DWMWindow parts with their atlas rectangles.
    pub fn dwm_parts(&self, class: i32) -> Vec<Part> {
        let mut parts: Vec<i32> = self.props.iter().filter(|p| p.2 == class && p.0 == TMT_ATLASRECT).map(|p| p.3).collect();
        parts.sort();
        parts.dedup();
        let four = |v: Option<Vec<i32>>| v.filter(|v| v.len() >= 4).map(|v| [v[0], v[1], v[2], v[3]]);
        parts
            .into_iter()
            .filter_map(|part| {
                let rect = four(self.ints(class, part, TMT_ATLASRECT))?;
                Some(Part {
                    part,
                    name: part_name(part).map(String::from).unwrap_or_else(|| format!("dwm-{part}")),
                    rect,
                    frames: self.ints(class, part, TMT_IMAGECOUNT).and_then(|v| v.first().copied()).unwrap_or(1).max(1),
                    sizing: four(self.ints(class, part, TMT_SIZINGMARGINS)),
                    content: four(self.ints(class, part, TMT_CONTENTMARGINS)),
                })
            })
            .collect()
    }
    /// The atlas the DWMWindow class points at (its DISKSTREAM property).
    pub fn atlas(&self, class: i32) -> Option<&Vec<u8>> {
        let id = self.props.iter().find(|p| p.2 == class && p.1 == TMT_DISKSTREAM).map(|p| if p.6.is_empty() { p.5 } else { i32::from_le_bytes(p.6[..4].try_into().unwrap()) })?;
        self.streams.get(&id.to_string()).or_else(|| self.streams.values().next())
    }
}

/// The glass colour the user had on Windows 7 (HKCU\Software\Microsoft\Windows\DWM).
#[derive(Debug, Clone, serde::Serialize)]
pub struct Colorization {
    pub color: u32,
    pub afterglow: u32,
    pub color_balance: u32,
    pub afterglow_balance: u32,
    pub blur_balance: u32,
    pub from: String,
}

impl Default for Colorization {
    /// Windows 7's own default, "Sky".
    fn default() -> Self {
        Colorization { color: 0x6b74b8fc, afterglow: 0x6b74b8fc, color_balance: 8, afterglow_balance: 43, blur_balance: 49, from: "Windows 7 default (Sky)".into() }
    }
}

pub fn colorization(volume: &Path) -> Colorization {
    let mut c = Colorization::default();
    let Some(users) = find_path_ci(volume, "Users") else { return c };
    for u in std::fs::read_dir(users).into_iter().flatten().flatten() {
        let name = u.file_name().to_string_lossy().into_owned();
        if name.eq_ignore_ascii_case("Default") || name.eq_ignore_ascii_case("Public") || name.eq_ignore_ascii_case("Default User") {
            continue;
        }
        let Some(f) = find_ci(&u.path(), "NTUSER.DAT") else { continue };
        let Ok(bytes) = std::fs::read(&f) else { continue };
        let Some(hive) = nt_hive::Hive::new(bytes.as_slice()).ok().or_else(|| nt_hive::Hive::without_validation(bytes.as_slice()).ok()) else { continue };
        let Ok(root) = hive.root_key_node() else { continue };
        let Some(Ok(dwm)) = root.subpath("Software\\Microsoft\\Windows\\DWM") else { continue };
        let get = |n: &str| dwm.value(n).and_then(|v| v.ok()).and_then(|v| v.dword_data().ok());
        if let Some(col) = get("ColorizationColor") {
            c.color = col;
            c.afterglow = get("ColorizationAfterglow").unwrap_or(col);
            c.color_balance = get("ColorizationColorBalance").unwrap_or(c.color_balance);
            c.afterglow_balance = get("ColorizationAfterglowBalance").unwrap_or(c.afterglow_balance);
            c.blur_balance = get("ColorizationBlurBalance").unwrap_or(c.blur_balance);
            c.from = format!("{name}'s Windows 7 settings");
            return c;
        }
    }
    c
}

/// Saves the frame pictures into out (extracted\aero): every DWMWindow part whole and
/// one file per state ("caption-close-1.png" is the close button under the mouse), the
/// atlas itself, and aero.json with the parts' margins and the glass colour.
pub fn extract(theme_file: &Path, volume: &Path, out: &Path, r: &Reporter) -> Result<usize> {
    let t = read_theme(theme_file)?;
    let class = t.class("DWMWindow").context("the theme has no DWMWindow class (not an Aero theme?)")?;
    let atlas_bytes = t.atlas(class).context("the theme's frame picture (atlas) is missing")?;
    let atlas = image::load_from_memory(atlas_bytes).context("the frame picture can't be read")?.to_rgba8();
    std::fs::create_dir_all(out)?;
    atlas.save(out.join("atlas.png"))?;
    let parts = t.dwm_parts(class);
    if parts.is_empty() {
        bail!("no frame parts found in the theme");
    }
    let mut n = 0;
    for p in &parts {
        let [l, tp, rt, b] = p.rect;
        if rt <= l || b <= tp || rt as u32 > atlas.width() || b as u32 > atlas.height() {
            continue;
        }
        let whole = image::imageops::crop_imm(&atlas, l as u32, tp as u32, (rt - l) as u32, (b - tp) as u32).to_image();
        whole.save(out.join(format!("{}.png", p.name)))?;
        n += 1;
        if p.frames > 1 {
            let fh = whole.height() / p.frames as u32;
            for k in 0..p.frames as u32 {
                image::imageops::crop_imm(&whole, 0, k * fh, whole.width(), fh).to_image().save(out.join(format!("{}-{k}.png", p.name)))?;
                n += 1;
            }
        }
    }
    let col = colorization(volume);
    let meta = serde_json::json!({
        "theme": theme_file.display().to_string(),
        "states": ["normal", "hover", "pressed", "disabled"],
        "parts": parts,
        "colorization": col,
    });
    std::fs::write(out.join("aero.json"), serde_json::to_vec_pretty(&meta)?)?;
    let named = parts.iter().filter(|p| part_name(p.part).is_some()).count();
    r.log(format!("    → extracted\\aero: {} frame parts ({named} with names: caption buttons, glows, glyphs at 96–192 dpi, glass texture), {n} pictures", parts.len()));
    r.log(format!("    glass colour: #{:08x} ({}), colour {} % · afterglow {} % · blur {} %", col.color, col.from, col.color_balance, col.afterglow_balance, col.blur_balance));
    Ok(n)
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_the_real_aero_theme() {
        let f = std::path::Path::new("/mnt/user-data/uploads/Kororythm SkinLab/tools/aero.msstyles");
        if !f.exists() {
            return;
        }
        let t = super::read_theme(f).unwrap();
        let c = t.class("DWMWindow").expect("DWMWindow class");
        let parts = t.dwm_parts(c);
        let close = parts.iter().find(|p| p.name == "caption-close").unwrap();
        assert_eq!(close.rect, [83, 568, 134, 656]);
        assert_eq!(close.frames, 4);
        assert_eq!(close.sizing, Some([20, 20, 6, 8]));
        assert!(t.atlas(c).unwrap().starts_with(b"\x89PNG"));
        let dir = std::env::temp_dir().join("skinlab-aero-test");
        let n = super::extract(f, std::path::Path::new("/nonexistent"), &dir, &crate::project::Reporter::default()).unwrap();
        assert!(n > 100 && dir.join("caption-min-1.png").exists() && dir.join("glass-reflection.png").exists());
    }
}
