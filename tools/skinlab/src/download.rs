//! Fetching the helper tools once (Real-ESRGAN, ffmpeg) into the project's tools folder.

use crate::project::Reporter;
use anyhow::{Context, Result};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub const REALESRGAN_URL: &str = if cfg!(windows) {
    "https://github.com/xinntao/Real-ESRGAN/releases/download/v0.2.5.0/realesrgan-ncnn-vulkan-20220424-windows.zip"
} else {
    "https://github.com/xinntao/Real-ESRGAN/releases/download/v0.2.5.0/realesrgan-ncnn-vulkan-20220424-ubuntu.zip"
};
pub const FFMPEG_URL: &str = "https://github.com/yt-dlp/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip";

/// Downloads url into file, reporting progress.
pub fn fetch(url: &str, file: &Path, r: &Reporter, what: &str) -> Result<()> {
    fetch_as(url, file, r, what, concat!("Kororythm-SkinLab/", env!("CARGO_PKG_VERSION")))
}

/// The same, with a given User-Agent (Microsoft's symbol server expects its own).
pub fn fetch_as(url: &str, file: &Path, r: &Reporter, what: &str, agent: &str) -> Result<()> {
    r.log(format!("Downloading {what} from {url}"));
    let res = ureq::get(url).set("User-Agent", agent).call().with_context(|| format!("couldn't download {what}"))?;
    let total: usize = res.header("Content-Length").and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut rd = res.into_reader();
    if let Some(d) = file.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = file.with_extension("part");
    let mut out = std::fs::File::create(&tmp)?;
    let mut buf = vec![0u8; 1 << 16];
    let mut got = 0usize;
    loop {
        let n = rd.read(&mut buf)?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n])?;
        got += n;
        if total > 0 {
            r.progress(got, total, format!("Downloading {what}… {} / {} MB", got >> 20, total >> 20));
        }
        if r.cancelled() {
            anyhow::bail!("stopped");
        }
    }
    drop(out);
    std::fs::rename(tmp, file)?;
    Ok(())
}

/// Unzips everything (or only entries whose file name matches `only`) into dir, flattening
/// one leading folder.
pub fn unzip(zipfile: &Path, dir: &Path, only: &[&str]) -> Result<()> {
    let mut z = zip::ZipArchive::new(std::fs::File::open(zipfile)?)?;
    for i in 0..z.len() {
        let mut e = z.by_index(i)?;
        if e.is_dir() {
            continue;
        }
        let Some(name) = e.enclosed_name() else { continue };
        let fname = name.file_name().unwrap().to_string_lossy().to_string();
        if !only.is_empty() && !only.iter().any(|o| o.eq_ignore_ascii_case(&fname)) {
            continue;
        }
        let rel: PathBuf = if only.is_empty() { name.components().skip(1).collect() } else { PathBuf::from(&fname) };
        let rel = if rel.as_os_str().is_empty() { PathBuf::from(&fname) } else { rel };
        let to = dir.join(rel);
        if let Some(p) = to.parent() {
            std::fs::create_dir_all(p)?;
        }
        let mut out = std::fs::File::create(&to)?;
        std::io::copy(&mut e, &mut out)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&to, std::fs::Permissions::from_mode(0o755));
        }
    }
    Ok(())
}

/// Real-ESRGAN (ncnn/Vulkan build), fetched once.
pub fn realesrgan(tools: &Path, r: &Reporter) -> Result<PathBuf> {
    let dir = tools.join("realesrgan");
    let exe = dir.join(if cfg!(windows) { "realesrgan-ncnn-vulkan.exe" } else { "realesrgan-ncnn-vulkan" });
    if exe.exists() {
        return Ok(exe);
    }
    let zipf = tools.join("realesrgan.zip");
    fetch(REALESRGAN_URL, &zipf, r, "Real-ESRGAN (about 45 MB, once)")?;
    std::fs::create_dir_all(&dir)?;
    // The zip has the program, its DLLs and models/ at the top level.
    let mut z = zip::ZipArchive::new(std::fs::File::open(&zipf)?)?;
    z.extract(&dir)?;
    let _ = std::fs::remove_file(&zipf);
    if !exe.exists() {
        // some builds wrap everything in a folder: look one level down
        for e in std::fs::read_dir(&dir)?.flatten() {
            let cand = e.path().join(exe.file_name().unwrap());
            if cand.exists() {
                return Ok(cand);
            }
        }
        anyhow::bail!("Real-ESRGAN downloaded but its program isn't in the zip");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755));
    }
    Ok(exe)
}

/// ffmpeg: Kororythm's own copy if it has one, one on PATH, or fetched once.
pub fn ffmpeg(tools: &Path, r: &Reporter) -> Result<PathBuf> {
    if let Ok(app) = std::env::var("APPDATA") {
        let k = Path::new(&app).join("Kororythm").join("tools").join("ffmpeg.exe");
        if k.exists() {
            return Ok(k);
        }
    }
    let local = tools.join(if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" });
    if local.exists() {
        return Ok(local);
    }
    if let Some(p) = std::env::var_os("PATH").and_then(|path| {
        std::env::split_paths(&path).map(|d| d.join(if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" })).find(|p| p.exists())
    }) {
        return Ok(p);
    }
    if !cfg!(windows) {
        anyhow::bail!("install ffmpeg to make videos");
    }
    let zipf = tools.join("ffmpeg.zip");
    fetch(FFMPEG_URL, &zipf, r, "ffmpeg (about 140 MB, once)")?;
    unzip(&zipf, tools, &["ffmpeg.exe"])?;
    let _ = std::fs::remove_file(&zipf);
    Ok(local)
}

/// Runs a helper without flashing a console window on Windows.
pub fn command(exe: &Path) -> std::process::Command {
    #[allow(unused_mut)]
    let mut c = std::process::Command::new(exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c
}
