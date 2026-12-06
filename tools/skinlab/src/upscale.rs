//! Step 7: upscale the chosen images 2x and 4x with Real-ESRGAN. Colour and transparency
//! go through separately (the model works on RGB), then are put back together; 2x is the
//! 4x result scaled down with Lanczos, which looks cleaner than a 2x model on UI art.

use crate::download;
use crate::project::*;
use anyhow::Result;
use image::{DynamicImage, GrayImage, ImageBuffer, Rgba, RgbaImage, imageops::FilterType};
use std::path::Path;

pub fn upscale(p: &Project, m: &mut Manifest, r: &Reporter) -> Result<()> {
    let work = p.out.join("work-upscale");
    let _ = std::fs::remove_dir_all(&work);
    for d in ["rgb", "alpha", "rgb4", "alpha4"] {
        std::fs::create_dir_all(work.join(d))?;
    }
    let chosen: Vec<usize> = m.resources.iter().enumerate().filter(|(_, x)| x.keep && x.out.ends_with(".png")).map(|(i, _)| i).collect();
    if chosen.is_empty() {
        anyhow::bail!("No images chosen: run steps 3 and 4 first");
    }
    let tool = match download::realesrgan(&p.tools_dir(), r) {
        Ok(t) => Some(t),
        Err(e) => {
            r.log(format!("Real-ESRGAN isn't available ({e:#}); using Lanczos scaling instead"));
            m.warn(Step::Upscale, format!("Upscale used Lanczos, not Real-ESRGAN: {e:#}"));
            None
        }
    };
    // Split every image into colour and alpha.
    let mut small = vec![];
    for (k, &i) in chosen.iter().enumerate() {
        let img = image::open(p.abs(&m.resources[i].out))?.to_rgba8();
        if img.width() < 8 || img.height() < 8 || tool.is_none() {
            small.push(i); // too small for the model: plain Lanczos
            continue;
        }
        let rgb = DynamicImage::ImageRgba8(img.clone()).to_rgb8();
        rgb.save(work.join("rgb").join(format!("{i}.png")))?;
        let a: GrayImage = ImageBuffer::from_fn(img.width(), img.height(), |x, y| image::Luma([img.get_pixel(x, y).0[3]]));
        DynamicImage::ImageLuma8(a).to_rgb8().save(work.join("alpha").join(format!("{i}.png")))?;
        if k % 20 == 0 {
            r.progress(k, chosen.len() * 3, "Preparing images");
        }
    }
    r.log(format!(
        "  {} images chosen in step 4; {} go through Real-ESRGAN, {} are resized with Lanczos (smaller than 8 px{})",
        chosen.len(),
        chosen.len() - small.len(),
        small.len(),
        if tool.is_none() { ", or Real-ESRGAN missing" } else { "" }
    ));
    if let Some(exe) = &tool {
        for (pass, (from, to)) in [("rgb", "rgb4"), ("alpha", "alpha4")].iter().enumerate() {
            r.progress(chosen.len() * (pass + 1), chosen.len() * 3, format!("Real-ESRGAN: {} (this takes a while on big sets)", if pass == 0 { "colour" } else { "transparency" }));
            r.log(format!("Running Real-ESRGAN on the {} pass ({} images, 4x, model realesrgan-x4plus)…", if pass == 0 { "colour" } else { "transparency" }, chosen.len() - small.len()));
            let t = std::time::Instant::now();
            let out = download::command(exe)
                .arg("-i").arg(work.join(from))
                .arg("-o").arg(work.join(to))
                .args(["-n", "realesrgan-x4plus", "-s", "4", "-f", "png"])
                .current_dir(exe.parent().unwrap())
                .output()?;
            if !out.status.success() {
                let msg = String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("").to_string();
                r.log(format!("Real-ESRGAN failed ({msg}); falling back to Lanczos. A GPU with Vulkan is needed."));
                m.warn(Step::Upscale, format!("Real-ESRGAN failed: {msg}"));
                break;
            }
            r.log(format!("  … {} pass done in {} s", if pass == 0 { "colour" } else { "transparency" }, t.elapsed().as_secs()));
        }
    }
    let mut done = 0;
    for &i in &chosen {
        let res = &m.resources[i];
        let orig = image::open(p.abs(&res.out))?.to_rgba8();
        let (w, h) = (orig.width(), orig.height());
        let c4 = work.join("rgb4").join(format!("{i}.png"));
        let a4 = work.join("alpha4").join(format!("{i}.png"));
        let up4: RgbaImage = if !small.contains(&i) && c4.exists() && a4.exists() {
            let c = image::open(&c4)?.to_rgb8();
            let a = image::open(&a4)?.to_luma8();
            ImageBuffer::from_fn(c.width(), c.height(), |x, y| {
                let p = c.get_pixel(x, y).0;
                let al = a.get_pixel(x.min(a.width() - 1), y.min(a.height() - 1)).0[0];
                Rgba([p[0], p[1], p[2], al])
            })
        } else {
            image::imageops::resize(&orig, w * 4, h * 4, FilterType::Lanczos3)
        };
        let up2 = image::imageops::resize(&up4, w * 2, h * 2, FilterType::Lanczos3);
        let rel = Path::new(&res.out).strip_prefix("extracted").unwrap_or(Path::new(&res.out)).to_path_buf();
        let f4 = p.out.join("upscaled").join("4x").join(&rel);
        let f2 = p.out.join("upscaled").join("2x").join(&rel);
        std::fs::create_dir_all(f4.parent().unwrap())?;
        std::fs::create_dir_all(f2.parent().unwrap())?;
        up4.save(&f4)?;
        up2.save(&f2)?;
        let res = &mut m.resources[i];
        res.up4 = p.rel(&f4);
        res.up2 = p.rel(&f2);
        done += 1;
        if done % 10 == 0 {
            r.progress(chosen.len() * 2 + done, chosen.len() * 3, "Saving 2x and 4x");
        }
    }
    let _ = std::fs::remove_dir_all(&work);
    r.log(format!("Upscaled {done} images to 2x and 4x into {}", p.out.join("upscaled").display()));
    m.mark(Step::Upscale, format!("{done} images at 2x and 4x{}", if tool.is_some() { " (Real-ESRGAN)" } else { " (Lanczos)" }));
    Ok(())
}
