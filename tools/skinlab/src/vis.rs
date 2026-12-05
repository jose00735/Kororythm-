//! Step 5: the visualizations. They are code (COM plug-ins), so they are found in the
//! volume's offline registry, loaded the way the player loads them, fed music, and every
//! preset is recorded. The loading happens in a separate process (`skinlab host-vis`), so
//! a plug-in that crashes on a newer Windows only fails its own recording.

use crate::download;
use crate::project::*;
use anyhow::{Context, Result};
use nt_hive::Hive;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::Stdio;

/// Reads Microsoft\MediaPlayer\Objects\Effects from the offline SOFTWARE hive, and each
/// effect's DLL from Classes\CLSID\{clsid}\InprocServer32.
pub fn find(hive_file: &Path, volume: &Path) -> Result<Vec<Visualization>> {
    let bytes = std::fs::read(hive_file).with_context(|| format!("can't read {}", hive_file.display()))?;
    let hive = match Hive::new(bytes.as_slice()) {
        Ok(h) => h,
        Err(_) => Hive::without_validation(bytes.as_slice()).map_err(|e| anyhow::anyhow!("the registry file can't be read: {e}"))?,
    };
    let root = hive.root_key_node().map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut out = vec![];
    for base in ["Microsoft\\MediaPlayer\\Objects\\Effects", "Wow6432Node\\Microsoft\\MediaPlayer\\Objects\\Effects"] {
        let Some(Ok(effects)) = root.subpath(base) else { continue };
        let Some(Ok(keys)) = effects.subkeys() else { continue };
        for k in keys.flatten() {
            let key_name = k.name().map(|n| n.to_string_lossy()).unwrap_or_default();
            // the values sit on the key itself or on its Properties subkey
            let props = k.subkey("Properties").and_then(|x| x.ok());
            let get = |name: &str| -> Option<String> {
                let from = |node: &nt_hive::KeyNode<&[u8]>| node.value(name).and_then(|v| v.ok()).and_then(|v| v.string_data().ok());
                props.as_ref().and_then(|p| from(p)).or_else(|| from(&k))
            };
            let Some(clsid) = get("classid").or_else(|| get("ClassId")) else { continue };
            let name = get("name").filter(|n| !n.starts_with('@')).unwrap_or(key_name.clone());
            if out.iter().any(|v: &Visualization| v.clsid.eq_ignore_ascii_case(&clsid)) {
                continue;
            }
            let wow = base.starts_with("Wow");
            let class = format!("{}Classes\\CLSID\\{}\\InprocServer32", if wow { "Wow6432Node\\" } else { "" }, clsid);
            let dll = root.subpath(&class).and_then(|x| x.ok()).and_then(|n| n.value("").and_then(|v| v.ok()).and_then(|v| v.string_data().ok()));
            let dll = dll.map(|d| on_volume(&d, volume, wow)).unwrap_or_default();
            out.push(Visualization { name, clsid, dll: dll.to_string_lossy().into_owned(), ..Default::default() });
        }
    }
    Ok(out)
}

/// "%SystemRoot%\system32\wmpvis.dll" or "C:\Windows\…" → the same file on the mounted volume.
fn on_volume(p: &str, volume: &Path, wow: bool) -> PathBuf {
    let mut s = p.trim_matches('"').to_string();
    for var in ["%SystemRoot%", "%windir%"] {
        if s.to_lowercase().starts_with(&var.to_lowercase()) {
            s = format!("Windows{}", &s[var.len()..]);
        }
    }
    if s.len() > 2 && s.as_bytes()[1] == b':' {
        s = s[3..].to_string();
    }
    if !s.contains('\\') && !s.contains('/') {
        s = format!("Windows\\{}\\{}", if wow { "SysWOW64" } else { "System32" }, s);
    }
    find_path_ci(volume, &s).unwrap_or_else(|| volume.join(s))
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
        m.warnings.push("No offline registry: visualizations skipped".into());
        m.mark(Step::Visualizations, "skipped (no registry on the volume)");
        return Ok(());
    };
    let volume = PathBuf::from(&m.source);
    let mut found = find(&hive, &volume)?;
    r.log(format!("The registry lists {} visualization(s): {}", found.len(), found.iter().map(|v| v.name.as_str()).collect::<Vec<_>>().join(", ")));
    let bin = p.out.join("visualizations").join("bin");
    std::fs::create_dir_all(&bin)?;
    for v in found.iter_mut() {
        let src = PathBuf::from(&v.dll);
        if src.is_file() {
            let to = bin.join(src.file_name().unwrap());
            std::fs::copy(&src, &to)?;
            v.copied = p.rel(&to);
            r.log(format!("  {} → {} ({})", v.name, src.display(), v.clsid));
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
        let mut cmd = download::command(&me);
        cmd.arg("host-vis").arg("--dll").arg(p.abs(&v.copied)).arg("--clsid").arg(&v.clsid).arg("--out").arg(&dir)
            .arg("--seconds").arg(opt.seconds.to_string()).arg("--size").arg(format!("{}x{}", opt.width, opt.height));
        if let Some(s) = &sys32 {
            cmd.arg("--deps").arg(s);
        }
        if let Some(song) = &opt.song {
            cmd.arg("--song").arg(song);
        }
        let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
        let out = child.stdout.take().unwrap();
        let mut presets = vec![];
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            if let Some(rest) = line.strip_prefix("preset ") {
                presets.push(rest.to_string());
                r.log(format!("    recording preset “{rest}”"));
            } else if let Some(rest) = line.strip_prefix("note ") {
                r.log(format!("    {rest}"));
            }
            if r.cancelled() {
                let _ = child.kill();
            }
        }
        let status = child.wait()?;
        let mut err = String::new();
        if let Some(mut e) = child.stderr.take() {
            use std::io::Read;
            let _ = e.read_to_string(&mut err);
        }
        v.presets = presets.clone();
        if !status.success() {
            v.error = format!("couldn't be hosted on this Windows: {}", err.lines().last().unwrap_or("it crashed"));
            r.log(format!("  {}: {}", v.name, v.error));
        }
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

pub fn sanitize(s: &str) -> String {
    s.chars().map(|c| if r#"<>:"/\|?*"#.contains(c) || c.is_control() { '_' } else { c }).collect::<String>().trim().to_string()
}
