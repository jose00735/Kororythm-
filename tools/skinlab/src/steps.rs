//! Steps 1–4, 8 and 9: locate, inventory, extract, classify, pack and report.

use crate::images;
use crate::project::*;
use anyhow::{Context, Result, bail};
use pelite::resources::{Entry, Name};
use pelite::{FileMap, PeFile};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// Where Windows Media Player 12 keeps its look on Windows 7 (and later).
const RESOURCE_FILES: [&str; 3] = ["wmploc.DLL", "wmp.dll", "wmpdxm.dll"];

/// Finds candidate Windows volumes: drive letters (or mount points) with WMP's files.
pub fn detect_volumes() -> Vec<PathBuf> {
    let mut out = vec![];
    #[cfg(windows)]
    {
        let sys = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into()).to_uppercase();
        for l in b'C'..=b'Z' {
            let root = PathBuf::from(format!("{}:\\", l as char));
            if format!("{}:", l as char) == sys {
                continue; // the running Windows, not the mounted one
            }
            if find_path_ci(&root, "Windows/System32/wmploc.DLL").is_some() {
                out.push(root);
            }
        }
    }
    #[cfg(not(windows))]
    for base in ["/mnt", "/media"] {
        if let Ok(rd) = std::fs::read_dir(base) {
            for e in rd.flatten() {
                if find_path_ci(&e.path(), "Windows/System32/wmploc.DLL").is_some() {
                    out.push(e.path());
                }
            }
        }
    }
    out
}

/// Accepts a drive root, the Windows folder or System32 itself.
fn windows_root(src: &Path) -> Option<PathBuf> {
    if find_path_ci(src, "Windows/System32").is_some() {
        return Some(src.to_path_buf());
    }
    if src.file_name().map(|n| n.to_string_lossy().eq_ignore_ascii_case("windows")).unwrap_or(false) {
        return src.parent().map(Path::to_path_buf);
    }
    if src.file_name().map(|n| n.to_string_lossy().eq_ignore_ascii_case("system32")).unwrap_or(false) {
        return src.parent()?.parent().map(Path::to_path_buf);
    }
    None
}

fn file_version(path: &Path) -> String {
    let Ok(map) = FileMap::open(path) else { return String::new() };
    let Ok(pe) = PeFile::from_bytes(&map) else { return String::new() };
    pe.resources()
        .ok()
        .and_then(|r| r.version_info().ok())
        .and_then(|v| v.fixed())
        .map(|f| {
            let v = f.dwFileVersion;
            format!("{}.{}.{}.{}", v.Major, v.Minor, v.Patch, v.Build)
        })
        .unwrap_or_default()
}

// ---------------------------------------------------------------- 1. Locate

pub fn locate(p: &Project, m: &mut Manifest, r: &Reporter) -> Result<()> {
    let root = windows_root(&p.source).with_context(|| {
        format!("{} doesn't look like a Windows volume (no Windows\\System32 in it). Pick the drive letter of the mounted Windows 7 volume.", p.source.display())
    })?;
    r.log(format!("Windows volume: {}", root.display()));
    let sys32 = find_path_ci(&root, "Windows/System32").unwrap();
    m.files.clear();
    m.source = root.to_string_lossy().into_owned();
    let add = |role: &str, path: PathBuf, m: &mut Manifest| {
        let size = std::fs::metadata(&path).map(|x| x.len()).unwrap_or(0);
        let version = if path.extension().map(|e| e.eq_ignore_ascii_case("dll") || e.eq_ignore_ascii_case("exe")).unwrap_or(false) { file_version(&path) } else { String::new() };
        r.log(format!("  found {role}: {} ({} KB{})", path.display(), size / 1024, if version.is_empty() { String::new() } else { format!(", version {version}") }));
        m.files.push(SourceFile { role: role.into(), path: path.to_string_lossy().into_owned(), size, version });
    };
    for f in RESOURCE_FILES {
        if let Some(path) = find_ci(&sys32, f) {
            add("resources", path, m);
        }
    }
    // Language files hold the localized resources (often the strings and some images).
    if let Ok(rd) = std::fs::read_dir(&sys32) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if e.path().is_dir() && n.len() == 5 && n.as_bytes()[2] == b'-' {
                for f in RESOURCE_FILES {
                    if let Some(mui) = find_ci(&e.path(), &format!("{f}.mui")) {
                        add("language", mui, m);
                    }
                }
            }
        }
    }
    if let Some(exe) = find_path_ci(&root, "Program Files/Windows Media Player/wmplayer.exe") {
        add("player", exe, m);
    }
    for skins in ["Program Files/Windows Media Player/Skins", "Program Files (x86)/Windows Media Player/Skins"] {
        if let Some(dir) = find_path_ci(&root, skins) {
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                if e.path().extension().map(|x| x.eq_ignore_ascii_case("wmz")).unwrap_or(false) {
                    add("skin", e.path(), m);
                }
            }
        }
    }
    if let Some(hive) = find_path_ci(&root, "Windows/System32/config/SOFTWARE") {
        add("registry", hive, m);
    }
    // The Windows 7 window frame (caption buttons, glass texture) for the Aero look.
    if let Some(theme) = find_path_ci(&root, "Windows/Resources/Themes/Aero/aero.msstyles") {
        add("theme", theme, m);
    }
    if !m.files.iter().any(|f| f.role == "resources") {
        bail!("Windows Media Player's resource files (wmploc.dll, wmp.dll) aren't on this volume. Is Windows Media Player installed on it?");
    }
    m.player_version = m.files.iter().find(|f| f.path.to_lowercase().ends_with("wmploc.dll")).map(|f| f.version.clone()).unwrap_or_default();
    let n = m.files.len();
    m.mark(Step::Locate, format!("{n} files found · Windows Media Player {}", m.player_version));
    Ok(())
}

// ---------------------------------------------------------------- 2. Inventory

fn type_name(n: &Name) -> String {
    match n {
        Name::Id(1) => "CURSOR".into(),
        Name::Id(2) => "BITMAP".into(),
        Name::Id(3) => "ICON".into(),
        Name::Id(4) => "MENU".into(),
        Name::Id(5) => "DIALOG".into(),
        Name::Id(6) => "STRING".into(),
        Name::Id(10) => "RCDATA".into(),
        Name::Id(12) => "GROUP_CURSOR".into(),
        Name::Id(14) => "GROUP_ICON".into(),
        Name::Id(16) => "VERSION".into(),
        Name::Id(23) => "HTML".into(),
        Name::Id(24) => "MANIFEST".into(),
        other => other.to_string(),
    }
}

/// Every resource leaf of a PE file: (type, name, language, bytes).
pub fn resources_of(map: &FileMap) -> Result<Vec<(String, String, u16, Vec<u8>)>> {
    let pe = PeFile::from_bytes(map).map_err(|e| anyhow::anyhow!("not a PE file: {e}"))?;
    let res = pe.resources().map_err(|e| anyhow::anyhow!("no resources: {e}"))?;
    let mut out = vec![];
    let root = res.root().map_err(|e| anyhow::anyhow!("{e}"))?;
    for t in root.entries() {
        let Ok(tn) = t.name() else { continue };
        let kind = type_name(&tn);
        let Ok(Entry::Directory(names)) = t.entry() else { continue };
        for n in names.entries() {
            let Ok(nn) = n.name() else { continue };
            let name = nn.to_string();
            let Ok(Entry::Directory(langs)) = n.entry() else { continue };
            for l in langs.entries() {
                let lang = match l.name() {
                    Ok(Name::Id(id)) => id as u16,
                    _ => 0,
                };
                if let Ok(Entry::DataEntry(d)) = l.entry() {
                    if let Ok(b) = d.bytes() {
                        out.push((kind.clone(), name.clone(), lang, b.to_vec()));
                    }
                }
            }
        }
    }
    Ok(out)
}

pub fn inventory(_p: &Project, m: &mut Manifest, r: &Reporter) -> Result<()> {
    m.resources.clear();
    let files: Vec<SourceFile> = m.files.iter().filter(|f| f.role == "resources" || f.role == "language" || f.role == "player").cloned().collect();
    for (i, f) in files.iter().enumerate() {
        r.progress(i, files.len(), format!("Reading {}", f.path));
        let map = match FileMap::open(Path::new(&f.path)) {
            Ok(m) => m,
            Err(e) => {
                r.log(format!("  can't open {}: {e}", f.path));
                continue;
            }
        };
        let short = Path::new(&f.path).file_name().unwrap().to_string_lossy().to_string();
        match resources_of(&map) {
            Ok(list) => {
                let mut counts: BTreeMap<String, usize> = BTreeMap::new();
                for (kind, name, lang, bytes) in list {
                    if matches!(kind.as_str(), "VERSION" | "MANIFEST" | "GROUP_CURSOR" | "CURSOR" | "MENU" | "DIALOG") {
                        continue;
                    }
                    let format = match kind.as_str() {
                        "STRING" => "strings".to_string(),
                        "GROUP_ICON" => "icongroup".to_string(),
                        "ICON" => {
                            if bytes.starts_with(b"\x89PNG") { "png".into() } else { "dib".into() }
                        }
                        _ => images::sniff(&bytes).to_string(),
                    };
                    *counts.entry(format!("{kind}:{format}")).or_default() += 1;
                    m.resources.push(Resource { file: short.clone(), kind, name, lang, size: bytes.len(), format, ..Default::default() });
                }
                r.log(format!("  {short}: {} resources — {}", counts.values().sum::<usize>(), counts.iter().map(|(k, v)| format!("{v} {k}")).collect::<Vec<_>>().join(", ")));
            }
            Err(e) => r.log(format!("  {short}: {e}")),
        }
    }
    let imgs = m.resources.iter().filter(|x| x.is_image()).count();
    m.mark(Step::Inventory, format!("{} resources, {imgs} of them images", m.resources.len()));
    Ok(())
}

// ---------------------------------------------------------------- 3. Extract

fn safe(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect::<String>().trim_matches('_').to_string()
}

pub fn extract(p: &Project, m: &mut Manifest, r: &Reporter) -> Result<()> {
    let base = p.out.join("extracted");
    let _ = std::fs::remove_dir_all(&base);
    // Re-read each file once, matching leaves to the inventory by (type, name, lang).
    let files: Vec<String> = m.files.iter().filter(|f| f.role == "resources" || f.role == "language" || f.role == "player").map(|f| f.path.clone()).collect();
    let total = m.resources.len().max(1);
    let mut done = 0;
    let mut written = 0;
    for path in files {
        let Ok(map) = FileMap::open(Path::new(&path)) else { continue };
        let short = Path::new(&path).file_name().unwrap().to_string_lossy().to_string();
        let Ok(list) = resources_of(&map) else { continue };
        let lookup: BTreeMap<(String, String, u16), Vec<u8>> = list.into_iter().map(|(k, n, l, b)| ((k, n, l), b)).collect();
        r.log(format!("  reading {short} ({} resources)…", lookup.len()));
        let mut saved: BTreeMap<&'static str, usize> = BTreeMap::new();
        let mut bytes_out = 0usize;
        let mut biggest = (0u32, 0u32, String::new());
        for res in m.resources.iter_mut().filter(|x| x.file == short) {
            if r.cancelled() {
                bail!("stopped");
            }
            done += 1;
            if done % 25 == 0 {
                r.progress(done, total, format!("Extracting {short}"));
            }
            let Some(bytes) = lookup.get(&(res.kind.clone(), res.name.clone(), res.lang)) else { continue };
            let dir = base.join(safe(&short)).join(safe(&res.kind));
            std::fs::create_dir_all(&dir)?;
            let stem = format!("{}{}", safe(&res.name), if res.lang != 0 && res.lang != 1033 { format!("_{}", res.lang) } else { String::new() });
            match res.format.as_str() {
                f if res.is_image() => {
                    if let Some(img) = images::decode(bytes, f, res.kind == "ICON") {
                        let out = dir.join(format!("{stem}.png"));
                        img.save(&out)?;
                        res.w = img.width();
                        res.h = img.height();
                        res.out = p.rel(&out);
                        written += 1;
                        *saved.entry("images").or_default() += 1;
                        bytes_out += bytes.len();
                        if img.width() * img.height() > biggest.0 * biggest.1 {
                            biggest = (img.width(), img.height(), format!("{}/{}", res.kind, res.name));
                        }
                    } else {
                        let out = dir.join(format!("{stem}.{f}"));
                        std::fs::write(&out, bytes)?;
                        res.out = p.rel(&out);
                        *saved.entry("images kept as-is (not decodable)").or_default() += 1;
                    }
                }
                "xml" | "text" => {
                    let ext = if res.format == "xml" { "xml" } else { "txt" };
                    let out = dir.join(format!("{stem}.{ext}"));
                    std::fs::write(&out, images::text_of(bytes))?;
                    res.out = p.rel(&out);
                    *saved.entry("layouts / text").or_default() += 1;
                }
                "strings" => {
                    let block: u32 = res.name.trim_start_matches('#').parse().unwrap_or(0);
                    let out = dir.join(format!("{stem}.txt"));
                    std::fs::write(&out, string_table(bytes, block))?;
                    res.out = p.rel(&out);
                    *saved.entry("string tables").or_default() += 1;
                }
                _ => {
                    let out = dir.join(format!("{stem}.bin"));
                    std::fs::write(&out, bytes)?;
                    res.out = p.rel(&out);
                    *saved.entry("other data").or_default() += 1;
                }
            }
        }
        if !saved.is_empty() {
            r.log(format!(
                "    → extracted\\{}: {}{}",
                safe(&short),
                saved.iter().map(|(k, v)| format!("{v} {k}")).collect::<Vec<_>>().join(", "),
                if biggest.0 > 0 { format!("; largest image {}×{} ({})", biggest.0, biggest.1, biggest.2) } else { String::new() }
            ));
            let _ = bytes_out;
        }
    }
    // Wrapped skins (.wmz) are zip files: unpack them too.
    for f in m.files.iter().filter(|f| f.role == "skin") {
        let dir = base.join("skins").join(safe(Path::new(&f.path).file_stem().unwrap().to_string_lossy().as_ref()));
        if let Ok(file) = std::fs::File::open(&f.path) {
            if let Ok(mut z) = zip::ZipArchive::new(file) {
                let _ = std::fs::create_dir_all(&dir);
                let _ = z.extract(&dir);
                r.log(format!("  unpacked skin {}", Path::new(&f.path).file_name().unwrap().to_string_lossy()));
            }
        }
    }
    // The Windows 7 frame: caption buttons, glows, glyphs and the glass texture.
    if let Some(theme) = m.files.iter().find(|f| f.role == "theme").map(|f| f.path.clone()) {
        r.log(format!("  reading the Windows 7 window frame from {theme}…"));
        match crate::aero::extract(Path::new(&theme), Path::new(&m.source), &base.join("aero"), r) {
            Ok(n) => written += n,
            Err(e) => {
                r.log(format!("    the window frame couldn't be read: {e:#}"));
                m.warn(Step::Extract, format!("Windows 7 frame not extracted: {e:#}"));
            }
        }
    } else {
        r.log("  no Aero theme on the volume (Windows\\Resources\\Themes\\Aero\\aero.msstyles): the window frame isn't extracted");
    }
    r.log(format!("Saved {written} images and the layouts and strings into {}", base.display()));
    m.mark(Step::Extract, format!("{written} images saved"));
    Ok(())
}

/// RT_STRING block n holds strings (n-1)*16 .. (n-1)*16+15, each a u16 length + UTF-16.
fn string_table(b: &[u8], block: u32) -> String {
    let mut s = String::new();
    let mut o = 0;
    for i in 0..16 {
        if o + 2 > b.len() {
            break;
        }
        let n = u16::from_le_bytes([b[o], b[o + 1]]) as usize;
        o += 2;
        if n > 0 && o + n * 2 <= b.len() {
            let w: Vec<u16> = b[o..o + n * 2].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            let _ = writeln!(s, "{}\t{}", block.saturating_sub(1) * 16 + i, String::from_utf16_lossy(&w).replace('\n', "\\n"));
        }
        o += n * 2;
    }
    s
}

// ---------------------------------------------------------------- 4. Classify

/// Puts an image in a group from its size and shape (the player's parts are recognisable:
/// round orb, wide thin seek tracks, button strips with several states side by side…).
pub fn group_of(res: &Resource) -> &'static str {
    let (w, h) = (res.w, res.h);
    if res.kind == "ICON" || res.kind == "GROUP_ICON" {
        return "icons";
    }
    if w == 0 || h == 0 {
        return "other";
    }
    let ratio = w as f32 / h as f32;
    if (40..=110).contains(&w) && (40..=110).contains(&h) && (0.85..=1.18).contains(&ratio) {
        return "orb";
    }
    if h <= 20 && w >= 60 {
        return "seek and sliders";
    }
    if h <= 64 && ratio >= 2.5 && w % h.max(1) == 0 && w / h <= 8 {
        return "button states";
    }
    if w <= 48 && h <= 48 {
        return "buttons and glyphs";
    }
    if w >= 300 && h >= 150 {
        return "backgrounds";
    }
    if w >= 64 || h >= 64 {
        return "glass and frames";
    }
    "other"
}

pub fn classify(_p: &Project, m: &mut Manifest, r: &Reporter) -> Result<()> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for res in m.resources.iter_mut().filter(|x| x.is_image() && !x.out.is_empty()) {
        let g = group_of(res);
        res.group = g.to_string();
        // Default: keep every part bigger than a few pixels; icons stay out (they're app icons).
        res.keep = g != "icons" && res.w >= 4 && res.h >= 4;
        *counts.entry(g).or_default() += 1;
    }
    for (g, n) in &counts {
        r.log(format!("  {g}: {n}"));
    }
    let kept = m.resources.iter().filter(|x| x.keep).count();
    m.mark(Step::Classify, format!("{kept} images chosen in {} groups", counts.len()));
    Ok(())
}

// ---------------------------------------------------------------- 8. Pack

pub fn pack(p: &Project, m: &mut Manifest, r: &Reporter) -> Result<()> {
    let dir = p.out.join("wmp12-skin");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    let mut parts = vec![];
    for res in m.resources.iter().filter(|x| x.keep && !x.out.is_empty()) {
        let id = format!("{}-{}-{}", safe(&res.file.to_lowercase().replace(".dll", "").replace(".mui", "")), safe(&res.kind).to_lowercase(), safe(&res.name).to_lowercase());
        let gdir = dir.join(safe(&res.group));
        std::fs::create_dir_all(&gdir)?;
        let mut files = serde_json::Map::new();
        for (scale, src) in [("1x", &res.out), ("2x", &res.up2), ("4x", &res.up4)] {
            if src.is_empty() {
                continue;
            }
            let name = if scale == "1x" { format!("{id}.png") } else { format!("{id}@{scale}.png") };
            std::fs::copy(p.abs(src), gdir.join(&name))?;
            files.insert(scale.into(), format!("{}/{name}", safe(&res.group)).into());
        }
        parts.push(serde_json::json!({
            "id": id, "group": res.group, "width": res.w, "height": res.h,
            "source": format!("{} {} {}", res.file, res.kind, res.name), "files": files,
        }));
    }
    // Recorded visualizations come along as videos.
    let mut vis = vec![];
    for v in &m.visualizations {
        for rec in &v.recordings {
            let src = p.abs(rec);
            if src.is_file() {
                let vdir = dir.join("visualizations");
                std::fs::create_dir_all(&vdir)?;
                let name = src.file_name().unwrap().to_string_lossy().to_string();
                std::fs::copy(&src, vdir.join(&name))?;
                vis.push(serde_json::json!({ "visualization": v.name, "file": format!("visualizations/{name}") }));
            }
        }
    }
    let skin = serde_json::json!({
        "name": "Windows Media Player 12",
        "source": format!("Extracted from Windows Media Player {} on {}", m.player_version, m.source),
        "note": "Extracted from your own copy of Windows for personal use. Microsoft owns these images: don't publish or redistribute them.",
        "parts": parts, "visualizations": vis,
    });
    std::fs::write(dir.join("skin.json"), serde_json::to_vec_pretty(&skin)?)?;
    std::fs::write(dir.join("README.txt"), "Kororythm SkinLab pack.\r\nThese images were extracted from your own Windows 7 installation for personal use.\r\nMicrosoft owns them: keep this pack private, don't publish or share it.\r\n\r\nskin.json lists every part with its group, size and its 1x / 2x / 4x files.\r\n")?;
    r.log(format!("Packed {} parts and {} recordings into {}", parts.len(), vis.len(), dir.display()));
    m.mark(Step::Pack, format!("{} parts, {} recordings", parts.len(), vis.len()));
    Ok(())
}

// ---------------------------------------------------------------- 9. Report

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub fn report(p: &Project, m: &mut Manifest, r: &Reporter) -> Result<()> {
    let mut h = String::new();
    let _ = write!(h, r#"<!doctype html><meta charset="utf-8"><title>SkinLab report</title>
<style>body{{font:14px system-ui,sans-serif;background:#0b0f14;color:#dfe7ef;margin:24px}}h1{{color:#00e5ff}}h2{{color:#ff9a3c;margin-top:28px}}
.grid{{display:flex;flex-wrap:wrap;gap:10px}}.it{{background:#141b24;border:1px solid #24303d;border-radius:6px;padding:6px;width:170px;font-size:11px}}
.it img{{max-width:158px;max-height:110px;image-rendering:auto;background:repeating-conic-gradient(#222 0 25%,#333 0 50%) 0 0/12px 12px;display:block;margin:0 auto 4px}}
.pair{{display:flex;gap:4px}}.pair img{{max-width:76px}}td,th{{padding:3px 10px;text-align:left;border-bottom:1px solid #24303d}}.muted{{color:#8a98a6}}.warn{{color:#ffb347}}
video{{max-width:420px;border:1px solid #24303d;border-radius:6px}}</style>
<h1>Kororythm SkinLab report</h1><p class="muted">Windows Media Player {} · from {} · these images are Microsoft's; keep them private.</p>"#, esc(&m.player_version), esc(&m.source));
    h.push_str("<h2>Steps</h2><table>");
    for s in Step::ALL {
        let d = m.done(s).map(|d| d.summary.as_str()).unwrap_or("not run");
        let _ = write!(h, "<tr><td>{}. {}</td><td>{}</td></tr>", s.number(), s.title(), esc(d));
    }
    h.push_str("</table><h2>Files found</h2><table>");
    for f in &m.files {
        let _ = write!(h, "<tr><td>{}</td><td>{}</td><td class=muted>{}</td></tr>", esc(&f.role), esc(&f.path), esc(&f.version));
    }
    h.push_str("</table>");
    let mut groups: BTreeMap<&str, Vec<&Resource>> = BTreeMap::new();
    for res in m.resources.iter().filter(|x| x.is_image() && !x.out.is_empty() && x.out.ends_with(".png")) {
        groups.entry(res.group.as_str()).or_default().push(res);
    }
    for (g, list) in groups {
        let _ = write!(h, "<h2>{} ({})</h2><div class=grid>", esc(if g.is_empty() { "unsorted" } else { g }), list.len());
        for res in list.iter().take(400) {
            let up = if res.up4.is_empty() { String::new() } else { format!(r#"<img src="{}" title="4x">"#, esc(&res.up4)) };
            let _ = write!(h, r#"<div class=it><div class=pair><img src="{}" title="original">{}</div>{} {} · {}×{}{}</div>"#,
                esc(&res.out), up, esc(&res.file), esc(&res.name), res.w, res.h, if res.keep { "" } else { " · <span class=muted>left out</span>" });
        }
        h.push_str("</div>");
    }
    h.push_str("<h2>Visualizations</h2>");
    if m.visualizations.is_empty() {
        h.push_str("<p class=muted>None recorded.</p>");
    }
    for v in &m.visualizations {
        let _ = write!(h, "<h3>{}</h3><p class=muted>{} · {} presets{}</p><div class=grid>", esc(&v.name), esc(&v.dll), v.presets.len(),
            if v.error.is_empty() { String::new() } else { format!(" · <span class=warn>{}</span>", esc(&v.error)) });
        for rec in &v.recordings {
            if rec.ends_with(".webm") {
                let _ = write!(h, r#"<video src="{}" controls loop muted></video>"#, esc(rec));
            } else {
                let _ = write!(h, r#"<div class=it><img src="{}"></div>"#, esc(rec));
            }
        }
        h.push_str("</div>");
    }
    if !m.warnings.is_empty() {
        h.push_str("<h2>Warnings</h2><ul>");
        for w in &m.warnings {
            let _ = write!(h, "<li class=warn>{}</li>", esc(w));
        }
        h.push_str("</ul>");
    }
    let out = p.out.join("report.html");
    std::fs::write(&out, h)?;
    r.log(format!("Wrote {}", out.display()));
    m.mark(Step::Report, "report.html written");
    Ok(())
}

/// One string from a DLL's string table, looking in its language files (xx-XX\name.mui)
/// first, where Windows keeps the translated text, then in the DLL itself.
pub fn string_of(dll: &Path, id: u32) -> Option<String> {
    let mut files = vec![];
    if let (Some(dir), Some(name)) = (dll.parent(), dll.file_name()) {
        let mui = format!("{}.mui", name.to_string_lossy()).to_lowercase();
        let mut langs: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.path().is_dir()).collect();
        langs.sort_by_key(|e| !e.file_name().to_string_lossy().eq_ignore_ascii_case("en-US"));
        for l in langs {
            for f in std::fs::read_dir(l.path()).into_iter().flatten().flatten() {
                if f.file_name().to_string_lossy().to_lowercase() == mui {
                    files.push(f.path());
                }
            }
        }
    }
    files.push(dll.to_path_buf());
    let block = id / 16 + 1;
    for f in files {
        let Ok(map) = FileMap::open(&f) else { continue };
        let Ok(list) = resources_of(&map) else { continue };
        for (kind, name, _, bytes) in list {
            if kind != "STRING" || name.trim_start_matches('#').parse::<u32>().ok() != Some(block) {
                continue;
            }
            for line in string_table(&bytes, block).lines() {
                if let Some((n, text)) = line.split_once('\t') {
                    if n.parse::<u32>().ok() == Some(id) && !text.trim().is_empty() {
                        return Some(text.replace('&', "").trim().to_string());
                    }
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod string_tests {
    #[test]
    fn reads_a_string_from_the_language_file() {
        let f = std::path::Path::new("/tmp/fakevol/vol/Windows/System32/wmploc.DLL");
        if f.exists() {
            assert_eq!(super::string_of(f, 1).as_deref(), Some("Play"));
        }
    }
}
