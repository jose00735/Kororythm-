//! Step 5: the visualizations. They are code (COM plug-ins), so they are found in the
//! volume's offline registry, loaded the way the player loads them, fed music, and every
//! preset is recorded. The loading happens in a separate process (`skinlab host-vis`), so
//! a plug-in that crashes on a newer Windows only fails its own recording.

use crate::download;
use crate::project::*;
use anyhow::Result;
use nt_hive::Hive;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::Stdio;

/// A registry file from the volume, with where its effects list and its classes live.
struct HiveFile {
    label: String,
    bytes: Vec<u8>,
    effects: Vec<&'static str>,
    classes: Vec<&'static str>,
}

fn open_hive(h: &HiveFile) -> Option<Hive<&[u8]>> {
    Hive::new(h.bytes.as_slice()).ok().or_else(|| Hive::without_validation(h.bytes.as_slice()).ok())
}

fn read_value(root: &nt_hive::KeyNode<&[u8]>, path: &str, name: &str) -> Option<String> {
    root.subpath(path)?.ok()?.value(name)?.ok()?.string_data().ok()
}

/// Every registry file that can list visualizations: the machine's SOFTWARE hive (64- and
/// 32-bit views) and each user's NTUSER.DAT / UsrClass.dat (per-user installs).
fn hives(software: &Path, volume: &Path, log: &mut Vec<String>) -> Vec<HiveFile> {
    let mut out = vec![];
    match std::fs::read(software) {
        Ok(bytes) => out.push(HiveFile {
            label: "SOFTWARE".into(),
            bytes,
            effects: vec!["Microsoft\\MediaPlayer\\Objects\\Effects", "Wow6432Node\\Microsoft\\MediaPlayer\\Objects\\Effects"],
            classes: vec!["Classes\\CLSID", "Wow6432Node\\Classes\\CLSID", "Classes\\Wow6432Node\\CLSID"],
        }),
        Err(e) => log.push(format!("can't read {}: {e}", software.display())),
    }
    if let Some(users) = find_path_ci(volume, "Users") {
        for u in std::fs::read_dir(users).into_iter().flatten().flatten() {
            let name = u.file_name().to_string_lossy().into_owned();
            if let Some(f) = find_ci(&u.path(), "NTUSER.DAT") {
                if let Ok(bytes) = std::fs::read(&f) {
                    out.push(HiveFile {
                        label: format!("{name}\\NTUSER.DAT"),
                        bytes,
                        effects: vec!["Software\\Microsoft\\MediaPlayer\\Objects\\Effects", "Software\\Wow6432Node\\Microsoft\\MediaPlayer\\Objects\\Effects"],
                        classes: vec!["Software\\Classes\\CLSID", "Software\\Classes\\Wow6432Node\\CLSID"],
                    });
                }
            }
            if let Some(f) = find_path_ci(&u.path(), "AppData/Local/Microsoft/Windows/UsrClass.dat") {
                if let Ok(bytes) = std::fs::read(&f) {
                    out.push(HiveFile { label: format!("{name}\\UsrClass.dat"), bytes, effects: vec![], classes: vec!["CLSID", "Wow6432Node\\CLSID"] });
                }
            }
        }
    }
    out
}

/// The folders where the player and its plug-ins usually sit on Windows 7.
const PLAYER_DIRS: [&str; 6] = [
    "Program Files/Windows Media Player",
    "Program Files (x86)/Windows Media Player",
    "Windows/System32",
    "Windows/SysWOW64",
    "Program Files/Windows Media Player/Visualizations",
    "Program Files (x86)/Windows Media Player/Visualizations",
];

/// Finds every visualization the volume knows about and the DLL that draws it. Writes
/// what it looked at into `log`, so a miss can be explained.
pub fn find(hive_file: &Path, volume: &Path, log: &mut Vec<String>) -> Result<Vec<Visualization>> {
    let files = hives(hive_file, volume, log);
    let opened: Vec<(&HiveFile, Hive<&[u8]>)> = files.iter().filter_map(|h| match open_hive(h) {
        Some(x) => Some((h, x)),
        None => {
            log.push(format!("{}: can't be read", h.label));
            None
        }
    }).collect();
    // The CLSID → DLL lookup checks every hive, since a per-user install registers there.
    let class_dll = |clsid: &str| -> Option<(String, bool, String)> {
        for (h, hive) in &opened {
            let Ok(root) = hive.root_key_node() else { continue };
            for c in &h.classes {
                if let Some(d) = read_value(&root, &format!("{c}\\{clsid}\\InprocServer32"), "") {
                    return Some((d, c.contains("Wow6432Node"), format!("{}\\{c}", h.label)));
                }
            }
        }
        None
    };
    let mut out: Vec<Visualization> = vec![];
    for (h, hive) in &opened {
        let Ok(root) = hive.root_key_node() else { continue };
        for base in &h.effects {
            let Some(Ok(effects)) = root.subpath(base) else {
                log.push(format!("{}\\{base}: not there", h.label));
                continue;
            };
            let Some(Ok(keys)) = effects.subkeys() else { continue };
            for k in keys.flatten() {
                let key_name = k.name().map(|n| n.to_string_lossy()).unwrap_or_default();
                // the values sit on the key itself or on its Properties subkey
                let props = k.subkey("Properties").and_then(|x| x.ok());
                let get = |name: &str| -> Option<String> {
                    let from = |node: &nt_hive::KeyNode<&[u8]>| node.value(name).and_then(|v| v.ok()).and_then(|v| v.string_data().ok());
                    props.as_ref().and_then(|p| from(p)).or_else(|| from(&k))
                };
                let Some(clsid) = get("classid").or_else(|| get("ClassId")).or_else(|| get("CLSID")) else {
                    log.push(format!("{}\\{base}\\{key_name}: no classid, skipped", h.label));
                    continue;
                };
                let clsid = if clsid.starts_with('{') { clsid } else { format!("{{{clsid}}}") };
                if out.iter().any(|v| v.clsid.eq_ignore_ascii_case(&clsid)) {
                    continue;
                }
                let raw_name = get("name").unwrap_or(key_name.clone());
                let name = display_name(&raw_name, volume);
                let wow_view = base.contains("Wow6432Node");
                let mut dll = None;
                match class_dll(&clsid) {
                    Some((d, wow, at)) => {
                        let f = on_volume(&d, volume, wow || wow_view);
                        log.push(format!("{name} {clsid}: registered in {at} as {d} → {}", if f.is_file() { f.display().to_string() } else { "not on the volume".into() }));
                        if f.is_file() {
                            dll = Some(f);
                        } else if let Some(file) = Path::new(&d.replace('\\', "/")).file_name() {
                            // Same file name in any of the player's folders.
                            dll = PLAYER_DIRS.iter().find_map(|dir| find_path_ci(volume, &format!("{dir}/{}", file.to_string_lossy())).filter(|f| f.is_file()));
                            if let Some(f) = &dll {
                                log.push(format!("  found it by name instead: {}", f.display()));
                            }
                        }
                    }
                    None => log.push(format!("{name} {clsid}: no DLL registered (built into the player)")),
                }
                // A built-in one (Alchemy, Bars and Waves…) lives inside the player's own DLLs:
                // try them all, the most likely first.
                let mut candidates = vec![];
                if dll.is_none() {
                    let resource_file = raw_name.strip_prefix("res://").and_then(|r| r.split('/').next()).map(|s| s.to_lowercase());
                    let mut names: Vec<String> = vec![];
                    if let Some(f) = &resource_file {
                        names.push(f.clone());
                    }
                    names.extend(["wmp.dll", "wmploc.dll", "mpvis.dll", "wmpvis.dll", "wmpeffects.dll", "wmpshare.dll"].map(String::from));
                    for n in names {
                        for dir in PLAYER_DIRS {
                            if let Some(f) = find_path_ci(volume, &format!("{dir}/{n}")).filter(|f| f.is_file()) {
                                let f = f.to_string_lossy().into_owned();
                                if !candidates.contains(&f) {
                                    candidates.push(f);
                                }
                            }
                        }
                    }
                    log.push(format!("  will try: {}", candidates.join(", ")));
                    dll = candidates.first().map(PathBuf::from);
                }
                out.push(Visualization {
                    name,
                    clsid,
                    dll: dll.map(|d| d.to_string_lossy().into_owned()).unwrap_or_default(),
                    candidates,
                    ..Default::default()
                });
            }
        }
    }
    Ok(out)
}

/// "%ProgramFiles%\Windows Media Player\mpvis.dll", "%SystemRoot%\system32\x.dll" or
/// "C:\Windows\…" → the same file on the mounted volume.
fn on_volume(p: &str, volume: &Path, wow: bool) -> PathBuf {
    let mut s = p.trim_matches('"').trim().to_string();
    let pf = if wow { "Program Files (x86)" } else { "Program Files" };
    let cpf = if wow { "Program Files (x86)\\Common Files" } else { "Program Files\\Common Files" };
    for (var, to) in [
        ("%SystemRoot%", "Windows"),
        ("%windir%", "Windows"),
        ("%ProgramFiles(x86)%", "Program Files (x86)"),
        ("%ProgramW6432%", "Program Files"),
        ("%ProgramFiles%", pf),
        ("%CommonProgramFiles(x86)%", "Program Files (x86)\\Common Files"),
        ("%CommonProgramW6432%", "Program Files\\Common Files"),
        ("%CommonProgramFiles%", cpf),
        ("%SystemDrive%", ""),
    ] {
        if let Some(i) = s.to_lowercase().find(&var.to_lowercase()) {
            s = format!("{}{}{}", &s[..i], to, &s[i + var.len()..]);
        }
    }
    let s = s.trim_start_matches(['\\', '/']).to_string();
    let s = if s.len() > 2 && s.as_bytes()[1] == b':' { s[2..].trim_start_matches(['\\', '/']).to_string() } else { s };
    let s = if !s.contains('\\') && !s.contains('/') { format!("Windows\\{}\\{}", if wow { "SysWOW64" } else { "System32" }, s) } else { s };
    if let Some(f) = find_path_ci(volume, &s.replace('\\', "/")) {
        return f;
    }
    // A 64-bit Windows keeps both "Program Files" folders: try the other one.
    let other = if s.starts_with("Program Files (x86)") { s.replacen("Program Files (x86)", "Program Files", 1) } else { s.replacen("Program Files", "Program Files (x86)", 1) };
    find_path_ci(volume, &other.replace('\\', "/")).unwrap_or_else(|| volume.join(s))
}

/// "res://wmploc.dll/RT_STRING/#5500" → the name the player shows ("Alchemy").
fn display_name(name: &str, volume: &Path) -> String {
    let Some(rest) = name.strip_prefix("res://") else { return name.to_string() };
    let mut parts = rest.split('/');
    let (Some(file), Some(_), Some(id)) = (parts.next(), parts.next(), parts.next()) else { return name.to_string() };
    let Ok(id) = id.trim_start_matches('#').parse::<u32>() else { return name.to_string() };
    for dir in ["Windows/System32", "Program Files/Windows Media Player", "Program Files (x86)/Windows Media Player", "Windows/SysWOW64"] {
        if let Some(f) = find_path_ci(volume, &format!("{dir}/{file}")) {
            if let Some(s) = crate::steps::string_of(&f, id) {
                return s;
            }
        }
    }
    format!("{file} #{id}")
}

pub struct RecordOptions {
    pub seconds: f32,
    pub width: u32,
    pub height: u32,
    pub song: Option<PathBuf>,
}

pub fn visualizations(p: &Project, m: &mut Manifest, r: &Reporter, opt: &RecordOptions) -> Result<()> {
    let Some(hive) = m.files.iter().find(|f| f.role == "registry").map(|f| PathBuf::from(&f.path)) else {
        r.log("The volume's registry (Windows\\System32\\config\\SOFTWARE) wasn't found, so the visualizations can't be listed. Skipping.");
        m.warn(Step::Visualizations, "No offline registry: visualizations skipped");
        m.mark(Step::Visualizations, "skipped (no registry on the volume)");
        return Ok(());
    };
    let volume = PathBuf::from(&m.source);
    let mut lookup = vec![];
    let mut found = find(&hive, &volume, &mut lookup)?;
    // Built-in ones aren't registered with a DLL: find the files that carry their class id.
    let wanted: Vec<(usize, [u8; 16])> = found.iter().enumerate().filter(|(_, v)| !v.candidates.is_empty()).filter_map(|(i, v)| Some((i, guid_bytes(&v.clsid)?))).collect();
    if !wanted.is_empty() {
        r.log(format!("Searching the volume's DLLs for {} built-in visualization(s)…", wanted.len()));
        let hits = scan_for_guids(&volume, &wanted.iter().map(|w| w.1).collect::<Vec<_>>(), r);
        for ((i, _), files) in wanted.iter().zip(hits) {
            let v = &mut found[*i];
            lookup.push(format!("{} {}: its class id is inside {}", v.name, v.clsid, if files.is_empty() { "no DLL".into() } else { files.iter().map(|f| f.display().to_string()).collect::<Vec<_>>().join(", ") }));
            let mut c: Vec<String> = files.iter().map(|f| f.to_string_lossy().into_owned()).collect();
            for old in std::mem::take(&mut v.candidates) {
                if !c.iter().any(|x| x.eq_ignore_ascii_case(&old)) {
                    c.push(old);
                }
            }
            v.dll = c[0].clone();
            // The player's own create function for it, from the DLL's class table.
            for f in &files {
                let Ok(b) = std::fs::read(f) else { continue };
                let Some(g) = guid_bytes(&v.clsid) else { continue };
                if let Some((rva, table)) = find_creator(&b, &g) {
                    let short = f.file_name().unwrap().to_string_lossy().into_owned();
                    v.creator = format!("{short}:{rva:x}");
                    let named = function_name(p, rva, &b).map(|n| format!(" ({n})")).unwrap_or_default();
                    r.log(format!("  {}: {short} keeps it in its class table at +{table:#x}; its create function is at +{rva:#x}{named}", v.name));
                    lookup.push(format!("{} {}: create function {short} +{rva:#x}{named}, table entry +{table:#x}", v.name, v.clsid));
                    // try that DLL first
                    c.retain(|x| x != &f.to_string_lossy().into_owned());
                    c.insert(0, f.to_string_lossy().into_owned());
                    v.dll = c[0].clone();
                    break;
                }
            }
            v.candidates = c;
        }
    }
    let bin = p.out.join("visualizations").join("bin");
    std::fs::create_dir_all(&bin)?;
    let _ = std::fs::write(p.out.join("visualizations").join("lookup.txt"), lookup.join("\r\n"));
    r.log(format!("The registry lists {} visualization(s): {}", found.len(), found.iter().map(|v| v.name.as_str()).collect::<Vec<_>>().join(", ")));
    r.log("(what was looked at is in visualizations\\lookup.txt)");
    for v in found.iter_mut() {
        let src = PathBuf::from(&v.dll);
        if src.is_file() {
            let copy = |src: &Path| -> Result<PathBuf> {
                let to = bin.join(src.file_name().unwrap());
                if !to.exists() {
                    std::fs::copy(src, &to)?;
                }
                Ok(to)
            };
            v.copied = p.rel(&copy(&src)?);
            let mut copies = vec![];
            for c in &v.candidates {
                copies.push(p.rel(&copy(Path::new(c))?));
            }
            v.candidates = copies;
            if v.candidates.is_empty() {
                r.log(format!("  {} → {} ({})", v.name, src.display(), v.clsid));
            } else {
                r.log(format!("  {} is built into the player: trying {} ({})", v.name, v.candidates.iter().map(|c| Path::new(c).file_name().unwrap().to_string_lossy().into_owned()).collect::<Vec<_>>().join(", "), v.clsid));
            }
        } else {
            v.error = format!("its DLL isn't on the volume ({})", v.dll);
            r.log(format!("  {}: {}", v.name, v.error));
        }
    }
    if !cfg!(windows) {
        r.log("Recording needs Windows: the visualizations were found and copied, but not recorded.");
        m.visualizations = found;
        m.mark(Step::Visualizations, "found (recording needs Windows)");
        return Ok(());
    }
    let ffmpeg = download::ffmpeg(&p.tools_dir(), r).ok();
    if ffmpeg.is_none() {
        r.log("ffmpeg isn't available: the frames stay as PNG files.");
    }
    let me = std::env::current_exe()?;
    let total = found.len().max(1);
    let sys32 = find_path_ci(&volume, "Windows/System32");
    // 32-bit plug-ins of a 64-bit Windows 7 use its SysWOW64 folder instead.
    let wow64 = find_path_ci(&volume, "Windows/SysWOW64");
    for (i, v) in found.iter_mut().enumerate() {
        if r.cancelled() {
            anyhow::bail!("stopped");
        }
        if !v.error.is_empty() {
            continue;
        }
        r.progress(i, total, format!("Recording {}", v.name));
        let dir = p.out.join("visualizations").join(sanitize(&v.name));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir)?;
        // A plug-in only loads into a process of its own kind: 32-bit DLLs (a 32-bit
        // Windows 7) go to the 32-bit recorder installed next to this program.
        let all: Vec<PathBuf> = if v.candidates.is_empty() { vec![p.abs(&v.copied)] } else { v.candidates.iter().map(|c| p.abs(c)).collect() };
        let (dll32, dll64): (Vec<PathBuf>, Vec<PathBuf>) = all.into_iter().partition(|d| is_32bit(d));
        let host32 = me.with_file_name("skinlab-x86.exe");
        let mut groups: Vec<(PathBuf, Vec<PathBuf>)> = vec![];
        if !dll64.is_empty() {
            groups.push((me.clone(), dll64));
        }
        if !dll32.is_empty() {
            groups.push((if cfg!(target_pointer_width = "32") { me.clone() } else { host32.clone() }, dll32));
        }
        let mut presets = vec![];
        let mut errors = vec![];
        let mut ok = false;
        for (host, dlls) in groups {
            if !host.exists() {
                errors.push(format!("the 32-bit recorder ({}) is missing: reinstall SkinLab", host.display()));
                continue;
            }
            let mut cmd = download::command(&host);
            cmd.arg("host-vis");
            for d in &dlls {
                cmd.arg("--dll").arg(d);
            }
            if !v.creator.is_empty() {
                cmd.arg("--creator").arg(&v.creator);
            }
            r.log(format!("    recorder: {}-bit ({}), trying {}", if host == host32 || cfg!(target_pointer_width = "32") { 32 } else { 64 }, host.file_name().unwrap().to_string_lossy(), dlls.iter().map(|d| d.file_name().unwrap().to_string_lossy().into_owned()).collect::<Vec<_>>().join(", ")));
            cmd.arg("--clsid").arg(&v.clsid).arg("--out").arg(&dir)
                .arg("--seconds").arg(opt.seconds.to_string()).arg("--size").arg(format!("{}x{}", opt.width, opt.height));
            let deps = if dlls.iter().any(|d| is_32bit(d)) && wow64.is_some() { &wow64 } else { &sys32 };
            if let Some(s) = deps {
                cmd.arg("--deps").arg(s);
            }
            if let Some(song) = &opt.song {
                cmd.arg("--song").arg(song);
            }
            let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
            let out = child.stdout.take().unwrap();
            presets.clear();
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if let Some(rest) = line.strip_prefix("preset ") {
                    presets.push(rest.to_string());
                    r.log(format!("    recording preset “{rest}”"));
                } else if let Some(dll) = line.strip_prefix("note made by ") {
                    v.copied = p.rel(&bin.join(dll));
                    r.log(format!("    drawn by {dll}"));
                } else if let Some(rest) = line.strip_prefix("note ") {
                    r.log(format!("    {rest}"));
                }
                if r.cancelled() {
                    let _ = child.kill();
                }
            }
            let status = child.wait()?;
            let _ = std::fs::remove_dir_all(dir.join("_dlls"));
            let mut err = String::new();
            if let Some(mut e) = child.stderr.take() {
                use std::io::Read;
                let _ = e.read_to_string(&mut err);
            }
            if status.success() {
                ok = true;
                break;
            }
            errors.push(err.lines().last().map(String::from).unwrap_or_else(|| crash_reason(status.code())));
        }
        if !ok {
            v.error = format!("couldn't be hosted on this Windows: {}", errors.join("; "));
            r.log(format!("  {}: {}", v.name, v.error));
        }
        v.presets = presets.clone();
        // Encode each preset's frames into a video, keep one still as a poster.
        for (k, title) in presets.iter().enumerate() {
            let frames = dir.join(format!("{k:02}"));
            if !frames.join("frame_00000.png").exists() {
                continue;
            }
            let base = format!("{:02} {}", k, sanitize(title));
            let poster = dir.join(format!("{base}.png"));
            let _ = std::fs::copy(frames.join("frame_00045.png"), &poster).or_else(|_| std::fs::copy(frames.join("frame_00000.png"), &poster));
            if let Some(ff) = &ffmpeg {
                let webm = dir.join(format!("{base}.webm"));
                let ok = download::command(ff)
                    .args(["-y", "-v", "error", "-framerate", "30", "-i"]).arg(frames.join("frame_%05d.png"))
                    .args(["-c:v", "libvpx-vp9", "-b:v", "0", "-crf", "30", "-pix_fmt", "yuv420p", "-row-mt", "1"])
                    .arg(&webm).status().map(|s| s.success()).unwrap_or(false);
                if ok {
                    let frames_n = std::fs::read_dir(&frames).map(|d| d.count()).unwrap_or(0);
                    r.log(format!("    encoded “{title}”: {frames_n} frames → {} ({} KB)", webm.file_name().unwrap().to_string_lossy(), webm.metadata().map(|m| m.len() / 1024).unwrap_or(0)));
                    v.recordings.push(p.rel(&webm));
                    let _ = std::fs::remove_dir_all(&frames); // the video has them
                    continue;
                }
            }
            v.recordings.push(p.rel(&poster));
        }
        r.log(format!("  {}: {} preset(s) recorded", v.name, v.recordings.len()));
    }
    let n: usize = found.iter().map(|v| v.recordings.len()).sum();
    m.visualizations = found;
    m.mark(Step::Visualizations, format!("{} visualization(s), {n} recording(s)", m.visualizations.len()));
    Ok(())
}

/// The DLLs a PE file needs: its import table and its delay-load table, as written.
pub fn imports_of(b: &[u8]) -> Vec<String> {
    let u16_at = |o: usize| b.get(o..o + 2).map(|x| u16::from_le_bytes([x[0], x[1]]) as usize);
    let u32_at = |o: usize| b.get(o..o + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]) as usize);
    let u64_at = |o: usize| b.get(o..o + 8).map(|x| u64::from_le_bytes(x.try_into().unwrap()));
    let mut out = vec![];
    let Some(pe) = u32_at(0x3c) else { return out };
    if b.get(pe..pe + 4) != Some(b"PE\0\0") {
        return out;
    }
    let (Some(nsec), Some(optsize)) = (u16_at(pe + 6), u16_at(pe + 20)) else { return out };
    let opt = pe + 24;
    let plus = u16_at(opt) == Some(0x20b);
    let image_base = if plus { u64_at(opt + 24).unwrap_or(0) } else { u32_at(opt + 28).unwrap_or(0) as u64 };
    let dirs = opt + if plus { 112 } else { 96 };
    let sections: Vec<(usize, usize, usize)> = (0..nsec)
        .filter_map(|i| {
            let h = opt + optsize + i * 40;
            Some((u32_at(h + 12)?, u32_at(h + 8)?.max(u32_at(h + 16)?), u32_at(h + 20)?))
        })
        .collect();
    let off = |rva: usize| sections.iter().find(|(va, size, _)| rva >= *va && rva < va + size).map(|(va, _, raw)| rva - va + raw);
    let cstr = |rva: usize| -> Option<String> {
        let o = off(rva)?;
        let end = b[o..].iter().position(|c| *c == 0)?;
        Some(String::from_utf8_lossy(&b[o..o + end]).into_owned())
    };
    // 1: imports (20-byte entries, name RVA at +12); 13: delay imports (32-byte entries,
    // name at +4, an RVA when bit 0 of the attributes is set, else an address).
    for (dir, size, name_at) in [(1usize, 20usize, 12usize), (13, 32, 4)] {
        let Some(rva) = u32_at(dirs + dir * 8).filter(|r| *r != 0) else { continue };
        let Some(mut o) = off(rva) else { continue };
        for _ in 0..512 {
            let Some(name) = u32_at(o + name_at) else { break };
            if name == 0 {
                break;
            }
            let rva = if dir == 13 && u32_at(o).unwrap_or(0) & 1 == 0 { (name as u64).wrapping_sub(image_base) as usize } else { name };
            if let Some(n) = cstr(rva) {
                if !out.iter().any(|x: &String| x.eq_ignore_ascii_case(&n)) {
                    out.push(n);
                }
            }
            o += size;
        }
    }
    out
}

/// "{6BF52A52-394A-11D3-B153-00C04F79FAA6}" → the 16 bytes a binary stores.
pub fn guid_bytes(s: &str) -> Option<[u8; 16]> {
    let h: String = s.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if h.len() != 32 {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&h[i * 2..i * 2 + 2], 16).ok();
    let mut b = [0u8; 16];
    for (k, i) in [3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15].into_iter().enumerate() {
        b[k] = byte(i)?;
    }
    Some(b)
}

/// Every DLL in the player's folders that contains each class id, the player's own files
/// first. Each file is read once for all ids.
fn scan_for_guids(volume: &Path, guids: &[[u8; 16]], r: &Reporter) -> Vec<Vec<PathBuf>> {
    let mut files: Vec<PathBuf> = vec![];
    for dir in PLAYER_DIRS {
        let Some(d) = find_path_ci(volume, dir) else { continue };
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let f = e.path();
            let ext = f.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
            if matches!(ext.as_str(), "dll" | "ocx" | "ax") && f.is_file() && !files.contains(&f) {
                files.push(f);
            }
        }
    }
    let rank = |f: &PathBuf| {
        let n = f.file_name().unwrap().to_string_lossy().to_lowercase();
        if n.contains("vis") { 0 } else if n.starts_with("wmp") || n.starts_with("mp") { 1 } else { 2 }
    };
    files.sort_by_key(|f| rank(f));
    let finders: Vec<memchr::memmem::Finder> = guids.iter().map(|g| memchr::memmem::Finder::new(g)).collect();
    let mut hits = vec![vec![]; guids.len()];
    for (i, f) in files.iter().enumerate() {
        if r.cancelled() {
            break;
        }
        if i % 25 == 0 {
            r.progress(i, files.len(), format!("Searching {}", f.file_name().unwrap().to_string_lossy()));
        }
        if f.metadata().map(|m| m.len() > 80 << 20).unwrap_or(true) {
            continue;
        }
        let Ok(b) = std::fs::read(f) else { continue };
        for (k, fd) in finders.iter().enumerate() {
            if fd.find(&b).is_some() {
                hits[k].push(f.clone());
            }
        }
    }
    hits
}

/// A built-in visualization's create function: the player keeps a class table of
/// {pointer to class id, pointer to create function, …}. Finds the class id in the file,
/// then a pointer to it followed by a pointer into code. Returns the function's offset in
/// the loaded DLL (RVA) and where the table entry sits (RVA).
pub fn find_creator(b: &[u8], guid: &[u8; 16]) -> Option<(usize, usize)> {
    let u16_at = |o: usize| b.get(o..o + 2).map(|x| u16::from_le_bytes([x[0], x[1]]) as usize);
    let u32_at = |o: usize| b.get(o..o + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]) as usize);
    let pe = u32_at(0x3c)?;
    if b.get(pe..pe + 4)? != b"PE\0\0" {
        return None;
    }
    let (nsec, optsize) = (u16_at(pe + 6)?, u16_at(pe + 20)?);
    let opt = pe + 24;
    let plus = u16_at(opt)? == 0x20b;
    let base = if plus { b.get(opt + 24..opt + 32).map(|x| u64::from_le_bytes(x.try_into().unwrap()))? } else { u32_at(opt + 28)? as u64 };
    // (virtual address, virtual size, raw size, raw offset, executable)
    let secs: Vec<(usize, usize, usize, usize, bool)> = (0..nsec)
        .filter_map(|i| {
            let h = opt + optsize + i * 40;
            Some((u32_at(h + 12)?, u32_at(h + 8)?, u32_at(h + 16)?, u32_at(h + 20)?, u32_at(h + 36)? & 0x2000_0000 != 0))
        })
        .collect();
    let rva_of = |off: usize| secs.iter().find(|s| off >= s.3 && off < s.3 + s.2).map(|s| off - s.3 + s.0);
    let in_code = |rva: usize| secs.iter().any(|s| s.4 && rva >= s.0 && rva < s.0 + s.1.max(s.2));
    let ptr = if plus { 8 } else { 4 };
    let read_ptr = |o: usize| -> Option<u64> { if plus { b.get(o..o + 8).map(|x| u64::from_le_bytes(x.try_into().unwrap())) } else { u32_at(o).map(|v| v as u64) } };
    let finder = memchr::memmem::Finder::new(guid);
    for goff in finder.find_iter(b) {
        let Some(grva) = rva_of(goff) else { continue };
        let va = base + grva as u64;
        let needle: Vec<u8> = if plus { va.to_le_bytes().to_vec() } else { (va as u32).to_le_bytes().to_vec() };
        for hit in memchr::memmem::find_iter(b, &needle) {
            let Some(next) = read_ptr(hit + ptr) else { continue };
            let Some(rva) = next.checked_sub(base).map(|r| r as usize) else { continue };
            if in_code(rva) {
                return Some((rva, rva_of(hit)?));
            }
        }
    }
    None
}

/// A recorder that died without a word: say why in plain words.
fn crash_reason(code: Option<i32>) -> String {
    match code.map(|c| c as u32) {
        Some(0xC000_0005) => "it crashed inside the Windows 7 code (access violation): it expects something only Media Player sets up".into(),
        Some(0xC000_0135) => "a DLL it needs is missing".into(),
        Some(0xC000_0409) => "it stopped itself (stack check failed)".into(),
        Some(0xC000_001D) => "it used an instruction this PC doesn't have".into(),
        Some(c) => format!("the recorder stopped (code {c:#x})"),
        None => "the recorder was stopped".into(),
    }
}

/// The name Ghidra gave a function (from step 6's notes), if step 6 has run.
fn function_name(p: &Project, rva: usize, dll: &[u8]) -> Option<String> {
    let base = {
        let pe = u32::from_le_bytes(dll.get(0x3c..0x40)?.try_into().ok()?) as usize;
        let opt = pe + 24;
        if dll.get(opt..opt + 2)? == [0x0b, 0x02] { u64::from_le_bytes(dll.get(opt + 24..opt + 32)?.try_into().ok()?) } else { u32::from_le_bytes(dll.get(opt + 28..opt + 32)?.try_into().ok()?) as u64 }
    };
    let at = format!("@ {:08x}", base + rva as u64);
    for e in std::fs::read_dir(p.out.join("study")).ok()?.flatten() {
        let Ok(calls) = std::fs::read_to_string(e.path().join("calls.txt")) else { continue };
        if let Some(line) = calls.lines().find(|l| l.contains(&at)) {
            return line.split(" @ ").next().map(String::from);
        }
    }
    None
}

/// The PE header's machine field says 0x14c for a 32-bit x86 DLL.
pub fn is_32bit(dll: &Path) -> bool {
    let Ok(b) = std::fs::read(dll) else { return false };
    let Some(off) = b.get(0x3c..0x40).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]) as usize) else { return false };
    b.get(off + 4..off + 6).map(|m| u16::from_le_bytes([m[0], m[1]]) == 0x14c).unwrap_or(false)
}

pub fn sanitize(s: &str) -> String {
    s.chars().map(|c| if r#"<>:"/\|?*"#.contains(c) || c.is_control() { '_' } else { c }).collect::<String>().trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_paths_map_onto_the_volume() {
        let v = std::env::temp_dir().join("skinlab-vis-test");
        let _ = std::fs::remove_dir_all(&v);
        std::fs::create_dir_all(v.join("Program Files/Windows Media Player")).unwrap();
        std::fs::create_dir_all(v.join("Windows/System32")).unwrap();
        std::fs::write(v.join("Program Files/Windows Media Player/mpvis.DLL"), b"x").unwrap();
        std::fs::write(v.join("Windows/System32/wmp.dll"), b"x").unwrap();
        let f = on_volume("%ProgramFiles%\\Windows Media Player\\mpvis.DLL", &v, false);
        assert!(f.is_file(), "{}", f.display());
        // a 32-bit view pointing at Program Files (x86) falls back to the other folder
        assert!(on_volume("%ProgramFiles%\\Windows Media Player\\mpvis.dll", &v, true).is_file());
        assert!(on_volume("\"C:\\Program Files\\Windows Media Player\\MPVIS.dll\"", &v, false).is_file());
        assert!(on_volume("%SystemRoot%\\System32\\wmp.dll", &v, false).is_file());
        assert!(on_volume("wmp.dll", &v, false).is_file());
        assert_eq!(display_name("Bars", &v), "Bars");
        assert_eq!(guid_bytes("{6BF52A52-394A-11D3-B153-00C04F79FAA6}").unwrap(), [0x52, 0x2A, 0xF5, 0x6B, 0x4A, 0x39, 0xD3, 0x11, 0xB1, 0x53, 0x00, 0xC0, 0x4F, 0x79, 0xFA, 0xA6]);
        let w = std::fs::read("target/i686-pc-windows-gnu/release/skinlab.exe").unwrap_or_default();
        if !w.is_empty() {
            let i = imports_of(&w);
            assert!(i.iter().any(|n| n.eq_ignore_ascii_case("KERNEL32.dll")), "{i:?}");
        }
        assert_eq!(display_name("res://nothere.dll/RT_STRING/#5500", &v), "nothere.dll #5500");
    }
}

#[cfg(test)]
mod creator_tests {
    #[test]
    fn finds_the_players_create_functions() {
        let Ok(b) = std::fs::read("/mnt/user-data/uploads/Kororythm SkinLab/visualizations/bin/wmp.dll") else { return };
        let bars = super::guid_bytes("{48501FF0-F6A9-11D2-9435-00A0C92A2F2D}").unwrap();
        let battery = super::guid_bytes("{8D2A317B-D98B-4efa-89D6-E49F0ACF98A1}").unwrap();
        // CBarsCtrl_CreateInstance @ 30dd6233, CBattery_CreateInstance @ 3120acc5 (base 30900000)
        assert_eq!(super::find_creator(&b, &bars).map(|x| x.0), Some(0x4d6233));
        assert_eq!(super::find_creator(&b, &battery).map(|x| x.0), Some(0x90acc5));
    }
}
